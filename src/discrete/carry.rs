//! Logical carried state and authenticated restoration.

use super::*;

/// First version of the logical TL carry shape, independent of any host codec.
pub const EXECUTION_CARRY_V1: u16 = 1;

/// The logical metadata of one execution binding's carry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionCarryHeader {
    /// Version of the logical carry shape.
    pub version: u16,
    /// Caller-owned prepared formula identity.
    pub formula: PreparedFormulaIdentity,
    /// Profile under which the property was prepared.
    pub profile: DiscreteProfile,
    /// Original admitted stream, including its graph extent.
    pub stream: ExecutionStream,
    /// Logical width of the retained row ring.
    pub capacity: u64,
    /// Exact cumulative and peak usage at the saved boundary.
    pub usage: ExecutionUsage,
    /// Explicit finite closure, if committed.
    pub closure: Option<ExecutionClosure>,
}

/// Host-carried logical data to authenticate and restore.
///
/// Rows are oldest first. Cells are row-major, one slot for each entry in the
/// plan's read order, with `None` only in a synthetic-false row.
#[derive(Clone, Copy, Debug)]
pub struct ExecutionCarryInput<'a> {
    /// Metadata associated with these rows.
    pub header: ExecutionCarryHeader,
    /// Admitted row metadata.
    pub rows: &'a [CarriedPosition],
    /// The exact known, missing, or conflicting cells for each row.
    pub cells: &'a [Option<AtomCell>],
}

/// An execution host that can authenticate saved carry for a live binding.
pub trait ExecutionRestoreHost: ExecutionHost {
    /// Checks the original saved data against the current registry, property
    /// and binding. The host must verify the complete carry and its origin.
    /// The host must check its cancellation and charge its authentication
    /// work under the caller's policy before traversing the payload.
    /// TL separately charges its own structural validation and installation.
    fn authenticate_carry(
        &mut self,
        property: PreparedProperty<'_, '_>,
        binding: ExecutionBindingIdentity,
        carry: &ExecutionCarryInput<'_>,
    ) -> Result<(), HostStop<Self::Payload>>;
}

/// Typed refusal to resume a saved execution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExecutionRestoreError<P> {
    /// The saved logical carry uses a version this implementation cannot read.
    UnsupportedVersion {
        /// Version in the supplied header.
        version: u16,
    },
    /// The saved formula identity or profile differs from the prepared property.
    PropertyMismatch,
    /// The original stream or declared capacity differs from the saved stream.
    StreamMismatch,
    /// The carry does not have the expected row/cell dimensions.
    CarryShape,
    /// A carried row violated position, activation, cell or loop invariants.
    InvalidRow {
        /// Zero-based index in oldest-first order.
        index: usize,
    },
    /// A carried usage total is inconsistent with the admitted ring.
    InvalidUsage,
    /// The payload describes an invalid finite closure.
    InvalidClosure,
    /// The host refused authentication or an execution resource.
    Execution(ExecutionError<P>),
}

impl<'plan, 'graph> ExecutionState<'plan, 'graph> {
    /// Lends the logical header of the carried execution.
    pub fn carry_header(&self) -> ExecutionCarryHeader {
        ExecutionCarryHeader {
            version: EXECUTION_CARRY_V1,
            formula: self.property.key.formula,
            profile: self.property.key.profile,
            stream: self.stream,
            capacity: self.positions.len() as u64,
            usage: self.usage,
            closure: self.closure,
        }
    }

    /// Lends one logical row. Offset zero is the oldest retained row.
    pub fn carry_row(&self, offset: usize) -> Option<(CarriedPosition, &[Option<AtomCell>])> {
        let position = self.carried_position(offset)?;
        let index = (self.start + offset) % self.positions.len();
        let start = index * self.slot_count;
        Some((position, &self.cells[start..start + self.slot_count]))
    }

    /// Restores authenticated carry without reading or replaying observations.
    ///
    /// The caller supplies the live property and binding, their original
    /// stream descriptor and live bounds. Before validation or allocation,
    /// the host authenticates the saved carry against those live identities.
    ///
    /// Implements: FR-043-AC-10
    pub fn restore<H: ExecutionRestoreHost>(
        property: PreparedProperty<'plan, 'graph>,
        binding: ExecutionBindingIdentity,
        stream: ExecutionStream,
        limits: ExecutionLimits,
        carry: ExecutionCarryInput<'_>,
        host: &mut H,
    ) -> Result<Self, ExecutionRestoreError<H::Payload>> {
        Self::check_restore_header(property, stream, limits, carry.header)?;
        let host_error = |error| ExecutionRestoreError::Execution(ExecutionError::Host(error));
        host.poll_cancel().map_err(host_error)?;
        host.authenticate_carry(property, binding, &carry)
            .map_err(host_error)?;
        Self::validate_restore_rows(property, &carry, host)?;
        Self::install_restore_rows(property, binding, stream, limits, carry, host)
    }

    pub(super) fn check_restore_header<P>(
        property: PreparedProperty<'plan, 'graph>,
        stream: ExecutionStream,
        limits: ExecutionLimits,
        header: ExecutionCarryHeader,
    ) -> Result<(), ExecutionRestoreError<P>> {
        if header.version != EXECUTION_CARRY_V1 {
            return Err(ExecutionRestoreError::UnsupportedVersion {
                version: header.version,
            });
        }
        if header.formula != property.key.formula || header.profile != property.key.profile {
            return Err(ExecutionRestoreError::PropertyMismatch);
        }
        if header.stream != stream
            || stream.extent != property.plan.graph.extent()
            || header.capacity != limits.max_carried_positions
        {
            return Err(ExecutionRestoreError::StreamMismatch);
        }
        Ok(())
    }

    pub(super) fn validate_restore_rows<H: ExecutionHost>(
        property: PreparedProperty<'plan, 'graph>,
        carry: &ExecutionCarryInput<'_>,
        host: &mut H,
    ) -> Result<(), ExecutionRestoreError<H::Payload>> {
        let slots = property.plan.read_order.len();
        if carry.rows.len() as u64 > carry.header.capacity
            || carry.rows.len().checked_mul(slots) != Some(carry.cells.len())
        {
            return Err(ExecutionRestoreError::CarryShape);
        }
        let work = u64::try_from(carry.rows.len())
            .ok()
            .and_then(|rows| u64::try_from(carry.cells.len()).ok()?.checked_add(rows))
            .and_then(|pass| pass.checked_mul(2))
            .ok_or(ExecutionRestoreError::Execution(
                ExecutionError::CountOverflow,
            ))?;
        charge_restore(host, work)?;
        validate_carry(property, slots, carry, host)
    }

    pub(super) fn install_restore_rows<H: ExecutionHost>(
        property: PreparedProperty<'plan, 'graph>,
        binding: ExecutionBindingIdentity,
        stream: ExecutionStream,
        limits: ExecutionLimits,
        carry: ExecutionCarryInput<'_>,
        host: &mut H,
    ) -> Result<Self, ExecutionRestoreError<H::Payload>> {
        let mut restored = Self::new(property, binding, stream, limits, host)
            .map_err(ExecutionRestoreError::Execution)?;
        for (row, saved) in restored.positions.iter_mut().zip(carry.rows) {
            *row = Some(*saved);
        }
        restored.cells[..carry.cells.len()].copy_from_slice(carry.cells);
        restored.len = carry.rows.len();
        if let Some(last) = carry.rows.last() {
            restored.last_cursor = Some(last.cursor);
            restored.last_position = Some(last.position);
            #[cfg(feature = "infinite-trace")]
            {
                restored.loop_closed = last.closes_loop;
            }
        }
        restored.usage = carry.header.usage;
        restored.closure = carry.header.closure;
        Ok(restored)
    }
}

fn charge_restore<H: ExecutionHost>(
    host: &mut H,
    work: u64,
) -> Result<(), ExecutionRestoreError<H::Payload>> {
    let host_error = |error| ExecutionRestoreError::Execution(ExecutionError::Host(error));
    host.poll_cancel().map_err(host_error)?;
    host.charge_work(work).map_err(host_error)
}

fn validate_carry<H: ExecutionHost>(
    property: PreparedProperty<'_, '_>,
    slots: usize,
    carry: &ExecutionCarryInput<'_>,
    _host: &mut H,
) -> Result<(), ExecutionRestoreError<H::Payload>> {
    let header = carry.header;
    let usage = header.usage;
    if usage.positions.min(header.capacity) != carry.rows.len() as u64 {
        return Err(ExecutionRestoreError::CarryShape);
    }
    let mut recent_valuations = 0u64;
    let mut synthetic_rows = 0u64;
    let mut previous = None;
    let mut loop_closed = false;
    let total_retained = usage.positions == carry.rows.len() as u64;
    for (index, row) in carry.rows.iter().copied().enumerate() {
        let bad = ExecutionRestoreError::InvalidRow { index };
        #[cfg(feature = "infinite-trace")]
        let closes_loop = row.closes_loop;
        #[cfg(not(feature = "infinite-trace"))]
        let closes_loop = false;
        let expected_synthetic = !closes_loop
            && matches!(
                header.stream.extent,
                DiscreteExtent::Closed { last } if row.position > header.stream.cutoff.map_or(last, |cutoff| cutoff.min(last))
            );
        if row.position < header.stream.origin
            || row.synthetic_false != expected_synthetic
            || previous.is_some_and(|prior: CarriedPosition| {
                row.cursor <= prior.cursor || (!closes_loop && row.position <= prior.position)
            })
            || (total_retained
                && index == 0
                && row.position == header.stream.origin
                && row.active != header.stream.active)
            || (matches!(header.stream.extent, DiscreteExtent::Open { .. })
                && header
                    .stream
                    .cutoff
                    .is_some_and(|cutoff| row.position > cutoff))
        {
            return Err(bad);
        }
        let cells = &carry.cells[index * slots..(index + 1) * slots];
        if cells
            .iter()
            .any(|cell| cell.is_none() != row.synthetic_false)
        {
            return Err(bad);
        }
        #[cfg(feature = "infinite-trace")]
        if !valid_loop_row(property, carry, slots, index, row, cells, _host)? {
            return Err(bad);
        }
        if !closes_loop && !row.synthetic_false {
            recent_valuations = recent_valuations
                .checked_add(slots as u64)
                .ok_or(ExecutionRestoreError::InvalidUsage)?;
        }
        synthetic_rows += u64::from(row.synthetic_false);
        previous = Some(row);
        loop_closed = closes_loop;
    }
    if let Some(closure) = header.closure {
        let last = previous.map(|row| ExecutionEnd {
            cursor: row.cursor,
            position: row.position,
        });
        if closure.last != last
            || property.key.profile == DiscreteProfile::InfiniteTraceV1
            || !matches!(header.stream.extent, DiscreteExtent::Open { .. })
        {
            return Err(ExecutionRestoreError::InvalidClosure);
        }
    }
    // The retained suffix cannot count as more rows than were committed,
    // and a synthetic row cannot also be the closing revisit.
    let possible_by_rows = usage.positions - synthetic_rows - u64::from(loop_closed);
    let mut real_position_bound = possible_by_rows;
    if let DiscreteExtent::Closed { last } = header.stream.extent {
        let end = header.stream.cutoff.map_or(last, |cutoff| cutoff.min(last));
        let possible = end
            .checked_sub(header.stream.origin)
            .map_or(0, |distance| distance.saturating_add(1));
        real_position_bound = real_position_bound.min(possible);
    }
    let valuations_bound = real_position_bound.checked_mul(slots as u64);
    let all_observed = matches!(header.stream.extent, DiscreteExtent::Open { .. })
        || carry
            .rows
            .first()
            .is_some_and(|row| !row.synthetic_false && (carry.rows.len() > 1 || !loop_closed));
    let wrong_valuations = if total_retained {
        recent_valuations != usage.valuations
    } else if all_observed {
        real_position_bound != possible_by_rows || valuations_bound != Some(usage.valuations)
    } else {
        usage.valuations < recent_valuations
            || valuations_bound.is_some_and(|bound| usage.valuations > bound)
    };
    if wrong_valuations
        || !usage.valuations.is_multiple_of(slots as u64)
        || usage.visited_states < usage.positions
        || usage.peak_history != carry.rows.len() as u64
        || usage.peak_formula_nodes != property.plan.summary.occurrence_count
        || usage.peak_support != property.plan.summary.atom_read_count
        || usage.peak_instances != 1
    {
        return Err(ExecutionRestoreError::InvalidUsage);
    }
    Ok(())
}

#[cfg(feature = "infinite-trace")]
fn valid_loop_row<H: ExecutionHost>(
    property: PreparedProperty<'_, '_>,
    carry: &ExecutionCarryInput<'_>,
    slots: usize,
    index: usize,
    row: CarriedPosition,
    cells: &[Option<AtomCell>],
    host: &mut H,
) -> Result<bool, ExecutionRestoreError<H::Payload>> {
    if !row.closes_loop {
        return Ok(row.loop_start.is_none());
    }
    if property.key.profile != DiscreteProfile::InfiniteTraceV1
        || row.loop_start != Some(row.position)
        || index + 1 != carry.rows.len()
    {
        return Ok(false);
    }
    charge_restore(host, index as u64)?;
    let source = carry.rows[..index]
        .iter()
        .position(|earlier| earlier.position == row.position);
    if let Some(source) = source {
        let original = carry.rows[source];
        if original.synthetic_false || original.active != row.active {
            return Ok(false);
        }
        charge_restore(host, slots as u64)?;
        return Ok(carry.cells[source * slots..(source + 1) * slots] == *cells);
    }
    // The closing append may have displaced its source in a full ring.
    Ok(carry.header.usage.positions > carry.header.capacity
        && carry
            .rows
            .first()
            .is_some_and(|earliest| earliest.position >= row.position))
}
