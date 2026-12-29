//! Reversible updates to one live execution binding.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

static NEXT_EXECUTION: AtomicU64 = AtomicU64::new(1);

/// The last admitted position at a nonempty finite end.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionEnd {
    /// Cursor of the last admitted append.
    pub cursor: u64,
    /// Owner position of the last admitted append.
    pub position: u64,
}

/// The original host's explicit authorization to close a finite stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionClosure {
    /// The last admitted row, or no row when the stream is empty.
    pub last: Option<ExecutionEnd>,
}

/// A failed attempt to close a live finite stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExecutionCloseError<P> {
    /// A different prepared property was supplied.
    PropertyMismatch,
    /// The host's requested boundary does not match the current cursor.
    EndMismatch,
    /// The original graph describes a closed or infinite stream.
    NotFiniteOpen,
    /// An explicit closure was already committed.
    AlreadyClosed,
    /// The transition stamp overflowed.
    CountOverflow,
    /// The host refused closure with its original payload.
    Host(HostStop<P>),
}

/// Failure to apply an undo to its original live state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionRollbackError {
    /// This undo has already been applied.
    Consumed,
    /// This undo belongs to a different state instance.
    ForeignState,
    /// This undo is stale or a later mutation must be undone first.
    OutOfOrder,
}

/// Owner-held undo for one accepted mutation of a live binding.
///
/// Handles are not durable state. Apply them in reverse mutation order, or
/// drop them to release the memory reserved for the captured data.
#[derive(Debug)]
#[must_use]
pub struct ExecutionUndo {
    state: u64,
    committed: u64,
    prior: u64,
    change: Option<UndoChange>,
}

#[derive(Debug)]
struct DisplacedRow {
    position: CarriedPosition,
    cells: Vec<Option<AtomCell>>,
    _storage: StorageReservation,
}

#[derive(Debug)]
struct AppendUndo {
    index: usize,
    displaced: Option<DisplacedRow>,
    start: usize,
    len: usize,
    last_cursor: Option<u64>,
    last_position: Option<u64>,
    #[cfg(feature = "infinite-trace")]
    loop_closed: bool,
    usage: ExecutionUsage,
}

#[derive(Debug)]
enum UndoChange {
    Append(AppendUndo),
    Usage(ExecutionUsage),
    Close,
}

#[derive(Debug)]
pub(super) struct TransitionIdentity {
    state: u64,
    current: u64,
    issued: u64,
}

impl TransitionIdentity {
    pub(super) fn new() -> Option<Self> {
        let state = NEXT_EXECUTION
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .ok()?;
        Some(Self {
            state,
            current: 0,
            issued: 0,
        })
    }

    pub(super) fn next(&self) -> Option<u64> {
        self.issued.checked_add(1)
    }

    pub(super) fn commit(&mut self, transition: u64) {
        self.current = transition;
        self.issued = transition;
    }

    fn undo(&self, committed: u64, change: UndoChange) -> ExecutionUndo {
        ExecutionUndo {
            state: self.state,
            committed,
            prior: self.current,
            change: Some(change),
        }
    }
}

impl ExecutionState<'_, '_> {
    /// Returns the committed explicit closure, if the host installed one.
    pub const fn closure(&self) -> Option<ExecutionClosure> {
        self.closure
    }

    pub(super) fn evaluation_extent(&self) -> DiscreteExtent {
        match self.closure {
            Some(end) => DiscreteExtent::Closed {
                last: end.last.map_or(self.stream.origin, |last| last.position),
            },
            None => self.stream.extent,
        }
    }

    /// Reversibly closes an originally open finite stream at its current boundary.
    ///
    /// The host explicitly supplies the boundary. Closure adds no observation,
    /// valuation, or implicit advance and preserves the admitted graph extent.
    ///
    /// Implements: FR-043-AC-12
    pub fn close<H: ExecutionHost>(
        &mut self,
        property: PreparedProperty<'_, '_>,
        closure: ExecutionClosure,
        host: &mut H,
    ) -> Result<ExecutionUndo, ExecutionCloseError<H::Payload>> {
        self.close_with_undo(property, closure, |_| Ok(()), host)
            .map(|(undo, ())| undo)
    }

    pub(super) fn close_with_undo<H, T, E>(
        &mut self,
        property: PreparedProperty<'_, '_>,
        closure: ExecutionClosure,
        reserve_undo: impl FnOnce(&mut H) -> Result<T, E>,
        host: &mut H,
    ) -> Result<(ExecutionUndo, T), E>
    where
        H: ExecutionHost,
        E: From<ExecutionCloseError<H::Payload>>,
    {
        if property.key != self.property.key || !std::ptr::eq(property.plan, self.property.plan) {
            return Err(ExecutionCloseError::PropertyMismatch.into());
        }
        if self.closure.is_some() {
            return Err(ExecutionCloseError::AlreadyClosed.into());
        }
        if !matches!(self.stream.extent, DiscreteExtent::Open { .. })
            || property.key.profile == DiscreteProfile::InfiniteTraceV1
        {
            return Err(ExecutionCloseError::NotFiniteOpen.into());
        }
        let last = self
            .last_cursor
            .zip(self.last_position)
            .map(|(cursor, position)| ExecutionEnd { cursor, position });
        if closure.last != last {
            return Err(ExecutionCloseError::EndMismatch.into());
        }
        let next = self
            .transition
            .next()
            .ok_or(ExecutionCloseError::CountOverflow)?;
        host.poll_cancel().map_err(ExecutionCloseError::Host)?;
        host.charge_work(1).map_err(ExecutionCloseError::Host)?;
        let storage = reserve_undo(host)?;
        let undo = self.transition.undo(next, UndoChange::Close);
        self.closure = Some(closure);
        self.transition.commit(next);
        Ok((undo, storage))
    }

    /// Adds host-reported usage with an undo for the same host transaction.
    ///
    /// Implements: FR-043-AC-11
    pub fn record_usage_reversible(
        &mut self,
        delta: ExecutionUsageDelta,
    ) -> Result<ExecutionUndo, UsageError> {
        let next = self.transition.next().ok_or(UsageError::CountOverflow)?;
        let undo = self.transition.undo(next, UndoChange::Usage(self.usage));
        self.record_usage(delta)?;
        Ok(undo)
    }

    pub(super) fn append_undo<H: ExecutionHost>(
        &self,
        index: usize,
        next: u64,
        host: &mut H,
    ) -> Result<ExecutionUndo, ExecutionError<H::Payload>> {
        let displaced = if let Some(position) = self.positions[index] {
            let bytes = self
                .slot_count
                .checked_mul(size_of::<Option<AtomCell>>())
                .and_then(|size| u64::try_from(size).ok())
                .ok_or(ExecutionError::CountOverflow)?;
            let storage = host.reserve_storage(bytes).map_err(ExecutionError::Host)?;
            if storage.bytes() < bytes {
                return Err(ExecutionError::StorageReservationTooSmall {
                    requested: bytes,
                    granted: storage.bytes(),
                });
            }
            let mut cells = Vec::new();
            cells.try_reserve_exact(self.slot_count).map_err(|_| {
                ExecutionError::AllocationFailure {
                    requested_bytes: bytes,
                }
            })?;
            let start = index * self.slot_count;
            cells.extend_from_slice(&self.cells[start..start + self.slot_count]);
            Some(DisplacedRow {
                position,
                cells,
                _storage: storage,
            })
        } else {
            None
        };
        Ok(self.transition.undo(
            next,
            UndoChange::Append(AppendUndo {
                index,
                displaced,
                start: self.start,
                len: self.len,
                last_cursor: self.last_cursor,
                last_position: self.last_position,
                #[cfg(feature = "infinite-trace")]
                loop_closed: self.loop_closed,
                usage: self.usage,
            }),
        ))
    }

    /// Reverses the latest mutation with its original handle.
    ///
    /// A failed attempt leaves both the state and handle available. A
    /// successful attempt consumes the handle and releases its row storage.
    ///
    /// Implements: FR-043-AC-11, FR-043-AC-12
    pub fn rollback(&mut self, undo: &mut ExecutionUndo) -> Result<(), ExecutionRollbackError> {
        if undo.change.is_none() {
            return Err(ExecutionRollbackError::Consumed);
        }
        if self.transition.state != undo.state {
            return Err(ExecutionRollbackError::ForeignState);
        }
        if self.transition.current != undo.committed {
            return Err(ExecutionRollbackError::OutOfOrder);
        }
        match undo.change.take().ok_or(ExecutionRollbackError::Consumed)? {
            UndoChange::Append(prior) => {
                let start = prior.index * self.slot_count;
                let cells = &mut self.cells[start..start + self.slot_count];
                if let Some(displaced) = prior.displaced {
                    self.positions[prior.index] = Some(displaced.position);
                    cells.copy_from_slice(&displaced.cells);
                } else {
                    self.positions[prior.index] = None;
                    cells.fill(None);
                }
                self.start = prior.start;
                self.len = prior.len;
                self.last_cursor = prior.last_cursor;
                self.last_position = prior.last_position;
                #[cfg(feature = "infinite-trace")]
                {
                    self.loop_closed = prior.loop_closed;
                }
                self.usage = prior.usage;
            }
            UndoChange::Usage(usage) => self.usage = usage,
            UndoChange::Close => self.closure = None,
        }
        self.transition.current = undo.prior;
        Ok(())
    }
}
