//! Scoped atom access shared by dense and pulled temporal visits.

use super::{
    TemporalCellResolution, TemporalError, TemporalLoopAdmission, TemporalLoopScope,
    TemporalObservation, TemporalPullLoopScope, TemporalVisit,
};
use crate::discrete::{AtomCell, AtomCellKey};
use tl_syntax::formula::discrete::AtomSlotIdentity;

/// The raw result of one requested temporal atom.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AtomAnswer {
    /// The owner supplies the exact cell, including any TL uncertainty.
    Cell(AtomCell),
    /// The owner retains a diagnostic and cannot supply a truth value.
    Blocked,
}

/// A source scoped to one position and binding.
pub trait TemporalAtoms {
    /// An immediate owner abort. TL returns it without conversion.
    type Error;

    /// Read a demanded cell on this visit.
    fn read(&mut self, key: AtomCellKey) -> Result<AtomAnswer, Self::Error>;
}

/// A scoped atom source that can authorize an exact closing visit.
pub trait TemporalPullLoopAdmission: TemporalAtoms {
    /// Confirm that this source owns the closing observation and target.
    fn admits(&mut self, scope: &TemporalPullLoopScope<'_>) -> bool;
}

/// Failure to settle one pulled visit. No successor is published.
#[derive(Debug, Eq, PartialEq)]
pub enum TemporalReadError<E> {
    /// The temporal machine rejected the visit or reached a bound.
    Temporal(TemporalError),
    /// The source immediately aborted a demanded read.
    Atom {
        /// Demanded cell.
        key: AtomCellKey,
        /// Original source error.
        source: E,
    },
    /// A demanded semantic value was blocked.
    Blocked {
        /// First observed blockage. The source owns diagnostic priority.
        key: AtomCellKey,
    },
}

impl<E> From<TemporalError> for TemporalReadError<E> {
    fn from(error: TemporalError) -> Self {
        Self::Temporal(error)
    }
}

pub(super) type ReadResult<T, E> = Result<T, TemporalReadError<E>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct AtomColumn {
    pub(super) index: usize,
    pub(super) identity: AtomSlotIdentity,
}

enum Source<'a, E> {
    Dense {
        cells: &'a [AtomCell],
        admission: Option<&'a dyn TemporalLoopAdmission>,
    },
    Pull {
        owner: PullOwner<'a, E>,
        answers: Vec<Option<AtomAnswer>>,
    },
    SyntheticFalse,
}

enum PullOwner<'a, E> {
    Unchecked(&'a mut dyn TemporalAtoms<Error = E>),
    Checked(&'a mut dyn TemporalPullLoopAdmission<Error = E>),
}

pub(super) struct VisitAtoms<'a, E> {
    source: Source<'a, E>,
    first_blocked: Option<AtomCellKey>,
    blocked_reads: u64,
    blocked_completions: Vec<Vec<TemporalCellResolution>>,
}

impl<'a, E> VisitAtoms<'a, E> {
    pub(super) fn dense(
        cells: &'a [AtomCell],
        admission: Option<&'a dyn TemporalLoopAdmission>,
    ) -> Self {
        Self::new(Source::Dense { cells, admission })
    }

    pub(super) fn pull(source: &'a mut impl TemporalAtoms<Error = E>) -> Self {
        Self::new(Source::Pull {
            owner: PullOwner::Unchecked(source),
            answers: Vec::new(),
        })
    }

    pub(super) fn checked(source: &'a mut impl TemporalPullLoopAdmission<Error = E>) -> Self {
        Self::new(Source::Pull {
            owner: PullOwner::Checked(source),
            answers: Vec::new(),
        })
    }

    pub(super) fn synthetic_false() -> Self {
        Self::new(Source::SyntheticFalse)
    }

    fn new(source: Source<'a, E>) -> Self {
        Self {
            source,
            first_blocked: None,
            blocked_reads: 0,
            blocked_completions: Vec::new(),
        }
    }

    pub(super) fn dense_len(&self) -> Option<usize> {
        match &self.source {
            Source::Dense { cells, .. } => Some(cells.len()),
            Source::Pull { .. } | Source::SyntheticFalse => None,
        }
    }

    pub(super) fn is_pulled(&self) -> bool {
        matches!(&self.source, Source::Pull { .. })
    }

    pub(super) fn has_loop_admission(&self) -> bool {
        matches!(
            &self.source,
            Source::Dense {
                admission: Some(_),
                ..
            } | Source::Pull {
                owner: PullOwner::Checked(_),
                ..
            }
        )
    }

    pub(super) fn authorize(&mut self, scope: TemporalPullLoopScope<'_>) -> bool {
        match &mut self.source {
            Source::Dense {
                cells,
                admission: Some(admission),
            } => admission.admits(&TemporalLoopScope::new(
                scope,
                TemporalObservation::new(scope.closing_visit(), cells),
            )),
            Source::Pull {
                owner: PullOwner::Checked(owner),
                ..
            } => owner.admits(&scope),
            _ => false,
        }
    }

    pub(super) fn read(
        &mut self,
        visit: TemporalVisit<'_>,
        column: AtomColumn,
        columns: usize,
    ) -> ReadResult<Option<AtomCell>, E> {
        let key = AtomCellKey {
            position: visit.position,
            slot: column.identity,
        };
        let answer = match &mut self.source {
            Source::Dense { cells, .. } => AtomAnswer::Cell(
                *cells
                    .get(column.index)
                    .ok_or(TemporalError::AtomCountMismatch)?,
            ),
            Source::SyntheticFalse => AtomAnswer::Cell(AtomCell::Known(false)),
            Source::Pull { owner, answers } => {
                if answers.is_empty() {
                    answers
                        .try_reserve_exact(columns)
                        .map_err(|_| TemporalError::Allocation)?;
                    answers.resize(columns, None);
                }
                let cached = answers
                    .get_mut(column.index)
                    .ok_or(TemporalError::InvalidProgramRow)?;
                if let Some(answer) = *cached {
                    answer
                } else {
                    let answer = match owner {
                        PullOwner::Unchecked(owner) => owner.read(key),
                        PullOwner::Checked(owner) => owner.read(key),
                    }
                    .map_err(|source| TemporalReadError::Atom { key, source })?;
                    *cached = Some(answer);
                    answer
                }
            }
        };
        match answer {
            AtomAnswer::Cell(cell) => Ok(Some(cell)),
            AtomAnswer::Blocked => {
                self.first_blocked.get_or_insert(key);
                self.use_blocked_sample()?;
                Ok(None)
            }
        }
    }

    pub(super) fn blocked_reads(&self) -> u64 {
        self.blocked_reads
    }

    pub(super) fn use_blocked_sample(&mut self) -> Result<(), TemporalError> {
        self.blocked_reads = self
            .blocked_reads
            .checked_add(1)
            .ok_or(TemporalError::CountOverflow)?;
        Ok(())
    }

    pub(super) fn blocked_checkpoint(&self) -> usize {
        self.blocked_completions.len()
    }

    pub(super) fn record_blocked_completion(
        &mut self,
        resolutions: Vec<TemporalCellResolution>,
        max_states: u64,
    ) -> Result<(), TemporalError> {
        if self.blocked_completions.len()
            >= usize::try_from(max_states).map_err(|_| TemporalError::CountOverflow)?
        {
            return Err(TemporalError::StateLimit);
        }
        self.blocked_completions
            .try_reserve(1)
            .map_err(|_| TemporalError::Allocation)?;
        self.blocked_completions.push(resolutions);
        Ok(())
    }

    pub(super) fn take_blocked_since(
        &mut self,
        checkpoint: usize,
    ) -> Result<Vec<Vec<TemporalCellResolution>>, TemporalError> {
        let mut blocked = Vec::new();
        let count = self
            .blocked_completions
            .len()
            .checked_sub(checkpoint)
            .ok_or(TemporalError::InvalidProgramRow)?;
        blocked
            .try_reserve_exact(count)
            .map_err(|_| TemporalError::Allocation)?;
        blocked.extend(self.blocked_completions.drain(checkpoint..));
        Ok(blocked)
    }

    pub(super) fn finish<T>(&self, result: ReadResult<T, E>) -> ReadResult<T, E> {
        let value = result?;
        if let Some(key) = self.first_blocked {
            return Err(TemporalReadError::Blocked { key });
        }
        Ok(value)
    }
}
