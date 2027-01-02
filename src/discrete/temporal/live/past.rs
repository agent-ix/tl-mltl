//! Finite ordered past summaries. Distances are relative to the real visit.

use super::super::{TemporalError, TemporalPastKind, TemporalPastPlan};

/// A Boolean recurrence represented by its results on false and true.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum HistoryTransform {
    /// Carry the previous value.
    Carry,
    /// Lose every earlier witness.
    Reject,
    /// A witness exists regardless of the previous value.
    Witness,
}

impl HistoryTransform {
    fn sample(guard: bool, witness: bool) -> Self {
        match (guard, witness) {
            (_, true) => Self::Witness,
            (true, false) => Self::Carry,
            (false, false) => Self::Reject,
        }
    }

    pub(super) fn apply(self, previous: bool) -> bool {
        match self {
            Self::Carry => previous,
            Self::Reject => false,
            Self::Witness => true,
        }
    }

    fn after(self, older: Self) -> Self {
        match self {
            Self::Carry => older,
            Self::Reject | Self::Witness => self,
        }
    }
}

/// A run of occupied distances with the same recurrence.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct HistoryBand {
    /// The youngest occupied distance in the run.
    pub youngest: u64,
    /// The oldest occupied distance in the run.
    pub oldest: u64,
    /// The ordered recurrence at each occupied distance.
    pub transform: HistoryTransform,
    /// Ordered operand truths for a positional history.
    pub operands: Option<[bool; 2]>,
}

/// Presence and the Boolean summaries of a distance region.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PreviousRegion {
    /// At least one observation belongs to this distance.
    pub present: bool,
    /// At least one observation was true.
    pub any: bool,
    /// Every observation was true.
    pub all: bool,
}

impl PreviousRegion {
    const EMPTY: Self = Self {
        present: false,
        any: false,
        all: true,
    };

    fn append(&mut self, value: bool) {
        self.present = true;
        self.any |= value;
        self.all &= value;
    }
}

/// All retained history for one signed past occurrence.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum LivePastMemory {
    /// Origin completion and the two regions for previous.
    Previous {
        /// Current distance, including every real zero-count visit.
        current: PreviousRegion,
        /// The preceding occupied distance, if any.
        previous: PreviousRegion,
        /// Before-origin completion applicable until the first counted edge.
        origin: Option<bool>,
    },
    /// Youngest currently viable witness for an inclusive zero-based window.
    Latest {
        /// A live witness distance, or an expired or absent witness.
        age: Option<u64>,
    },
    /// Canonical distance regions and a possible unbounded tail.
    Window {
        /// Occupied relative distances, youngest first.
        bands: Vec<HistoryBand>,
        /// The recurrence over the folded open tail, if the upper end is open.
        tail: Option<bool>,
    },
}

impl LivePastMemory {
    pub(super) fn initial(
        plan: TemporalPastPlan,
        virtual_left: bool,
        virtual_right: bool,
        positional: bool,
    ) -> Result<Self, TemporalError> {
        use TemporalPastKind::{StrongPrevious, WeakPrevious};
        if matches!(plan.kind, StrongPrevious | WeakPrevious) {
            return Ok(Self::Previous {
                current: PreviousRegion::EMPTY,
                previous: PreviousRegion::EMPTY,
                origin: Some(virtual_left),
            });
        }

        let virtual_transform = transform(plan.kind, virtual_left, virtual_right);
        if let (0, Some(end)) = (plan.interval.start, plan.interval.end) {
            return Ok(Self::Latest {
                age: (end >= 1 && virtual_transform.apply(false)).then_some(1),
            });
        }
        let bands = match plan.interval.end.filter(|&end| end >= 1) {
            Some(end) => super::super::singleton(HistoryBand {
                youngest: 1,
                oldest: end,
                transform: virtual_transform,
                operands: positional.then_some([virtual_left, virtual_right]),
            })?,
            None => Vec::new(),
        };
        Ok(Self::Window {
            bands,
            tail: plan.interval.end.is_none().then_some(false),
        })
    }

    pub(super) fn clear_virtual(&mut self) {
        match self {
            Self::Previous { origin, .. } => *origin = None,
            Self::Latest { age } => *age = None,
            Self::Window { bands, .. } => bands.clear(),
        }
    }

    pub(super) fn seed_virtual(
        &mut self,
        plan: TemporalPastPlan,
        youngest: u64,
        oldest: u64,
        left: bool,
        right: bool,
        positional: bool,
    ) -> Result<(), TemporalError> {
        let transform = transform(plan.kind, left, right);
        match self {
            Self::Previous { origin, .. } => *origin = Some(left),
            Self::Latest { age } => match transform {
                HistoryTransform::Witness => *age = Some(youngest),
                HistoryTransform::Reject => *age = None,
                HistoryTransform::Carry => {}
            },
            Self::Window { bands, .. } => {
                let operands = positional.then_some([left, right]);
                if let Some(first) = bands.first_mut().filter(|first| {
                    first.youngest.checked_sub(1) == Some(oldest)
                        && first.transform == transform
                        && first.operands == operands
                }) {
                    first.youngest = youngest;
                } else {
                    bands
                        .try_reserve(1)
                        .map_err(|_| TemporalError::Allocation)?;
                    bands.insert(
                        0,
                        HistoryBand {
                            youngest,
                            oldest,
                            transform,
                            operands,
                        },
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn try_clone(&self) -> Result<Self, TemporalError> {
        match self {
            Self::Window { bands, tail } => Ok(Self::Window {
                bands: super::super::try_clone_vec(bands)?,
                tail: *tail,
            }),
            Self::Previous {
                current,
                previous,
                origin,
            } => Ok(Self::Previous {
                current: *current,
                previous: *previous,
                origin: *origin,
            }),
            Self::Latest { age } => Ok(Self::Latest { age: *age }),
        }
    }

    pub(super) fn retained_regions(&self) -> usize {
        match self {
            Self::Previous {
                current,
                previous,
                origin,
            } => {
                usize::from(current.present)
                    + usize::from(previous.present)
                    + usize::from(origin.is_some())
            }
            Self::Latest { age } => usize::from(age.is_some()),
            Self::Window { bands, tail } => bands.len() + usize::from(tail.is_some()),
        }
    }

    /// Resolve facts independent of an unavailable current operand without
    /// committing any provisional update.
    pub(super) fn partial_value(
        &self,
        plan: TemporalPastPlan,
        counted: bool,
        positional: bool,
        left: Option<bool>,
        right: Option<bool>,
    ) -> Result<Option<bool>, TemporalError> {
        let mut result = None;
        for left_value in [false, true]
            .into_iter()
            .filter(|value| left.is_none_or(|left| left == *value))
        {
            for right_value in [false, true].into_iter().filter(|value| {
                right.is_none_or(|right| right == *value)
                    && (plan.right.is_some_and(|row| row != plan.left) || left_value == *value)
            }) {
                let value = self.try_clone()?.advance(
                    plan,
                    counted,
                    positional,
                    left_value,
                    right_value,
                    usize::MAX,
                )?;
                if result.is_some_and(|result| result != value) {
                    return Ok(None);
                }
                result = Some(value);
            }
        }
        Ok(result)
    }

    pub(super) fn advance(
        &mut self,
        plan: TemporalPastPlan,
        counted: bool,
        positional: bool,
        left: bool,
        right: bool,
        max_regions: usize,
    ) -> Result<bool, TemporalError> {
        let sample = transform(plan.kind, left, right);
        let value = match self {
            Self::Previous {
                current,
                previous,
                origin,
            } => {
                if counted {
                    *previous = std::mem::replace(current, PreviousRegion::EMPTY);
                    *origin = None;
                }
                current.append(left);
                let weak = plan.kind == TemporalPastKind::WeakPrevious;
                let value = if previous.present {
                    if weak {
                        previous.all
                    } else {
                        previous.any
                    }
                } else {
                    origin.unwrap_or(weak)
                };
                if positional {
                    *previous = PreviousRegion::EMPTY;
                    *origin = None;
                }
                value
            }
            Self::Latest { age } => {
                let end = plan.interval.end.ok_or(TemporalError::InvalidProgramRow)?;
                *age = match sample {
                    HistoryTransform::Witness => Some(0),
                    HistoryTransform::Reject => None,
                    HistoryTransform::Carry if counted => age
                        .and_then(|age| age.checked_add(1))
                        .filter(|&age| age <= end),
                    HistoryTransform::Carry => *age,
                };
                let value = dual_result(plan.kind, age.is_some());
                if positional && *age == Some(end) {
                    *age = None;
                }
                value
            }
            Self::Window { bands, tail } => {
                let lower = plan.interval.start;
                if counted {
                    if let Some(end) = plan.interval.end {
                        shift(bands, end);
                    } else if let Some(last) = lower.checked_sub(u64::from(positional)) {
                        let have_tail = tail.as_mut().ok_or(TemporalError::InvalidProgramRow)?;
                        if let Some(band) = bands.last().filter(|band| band.oldest == last) {
                            *have_tail = band.transform.apply(*have_tail);
                        }
                        shift(bands, last);
                    }
                }
                if lower == 0 && plan.interval.end.is_none() {
                    let tail = tail.as_mut().ok_or(TemporalError::InvalidProgramRow)?;
                    *tail = sample.apply(*tail);
                } else {
                    append(bands, sample, positional.then_some([left, right]))?;
                }
                let mut value = tail.unwrap_or(false);
                for band in bands.iter().rev().take_while(|band| band.oldest >= lower) {
                    value = band.transform.apply(value);
                }
                if positional {
                    if let Some(end) = plan.interval.end {
                        bands.retain_mut(|band| {
                            if band.youngest >= end {
                                return false;
                            }
                            band.oldest = band.oldest.min(end - 1);
                            true
                        });
                    }
                }
                dual_result(plan.kind, value)
            }
        };
        if self.retained_regions() > max_regions {
            return Err(TemporalError::PastMemoryLimit);
        }
        Ok(value)
    }
}

pub(super) fn transform(kind: TemporalPastKind, left: bool, right: bool) -> HistoryTransform {
    use TemporalPastKind::*;
    match kind {
        Once => HistoryTransform::sample(true, left),
        Historically => HistoryTransform::sample(true, !left),
        Since => HistoryTransform::sample(left, right),
        Triggered => HistoryTransform::sample(!left, !right),
        StrongPrevious | WeakPrevious => HistoryTransform::Carry,
    }
}

pub(super) fn dual_result(kind: TemporalPastKind, value: bool) -> bool {
    value
        ^ matches!(
            kind,
            TemporalPastKind::Historically | TemporalPastKind::Triggered
        )
}

fn shift(bands: &mut Vec<HistoryBand>, end: u64) {
    bands.retain_mut(|band| {
        if band.youngest >= end {
            return false;
        }
        band.youngest += 1;
        band.oldest = band.oldest.min(end - 1) + 1;
        true
    });
}

fn append(
    bands: &mut Vec<HistoryBand>,
    sample: HistoryTransform,
    operands: Option<[bool; 2]>,
) -> Result<(), TemporalError> {
    let mut combined = sample;
    if let Some(first) = bands.first_mut().filter(|first| first.youngest == 0) {
        combined = sample.after(first.transform);
        if combined == first.transform && operands == first.operands {
            return Ok(());
        }
        if first.oldest == 0 {
            bands.remove(0);
        } else {
            first.youngest = 1;
        }
    }
    if let Some(first) = bands.first_mut().filter(|first| {
        first.youngest == 1 && first.transform == combined && first.operands == operands
    }) {
        first.youngest = 0;
    } else {
        bands
            .try_reserve(1)
            .map_err(|_| TemporalError::Allocation)?;
        bands.insert(
            0,
            HistoryBand {
                youngest: 0,
                oldest: 0,
                transform: combined,
                operands,
            },
        );
    }
    Ok(())
}
