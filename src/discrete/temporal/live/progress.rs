//! Visit-local expansion of a finite liveness configuration.

use super::*;
use crate::discrete::temporal::{TemporalFormulaKind as Formula, record_resolution_slot};

#[derive(Clone, Copy)]
struct Work {
    task: TemporalTask,
    history: Option<LiveHistoryOwner>,
}

struct Branch {
    phase: LivePhase,
    work: Vec<Work>,
    next: Vec<LiveAssertion>,
    discharged: Vec<LiveOccurrence>,
    history: Vec<(LiveOccurrence, LivePastMemory)>,
    truth: Vec<Option<bool>>,
    guesses: Vec<(u64, bool)>,
    resolutions: Vec<TemporalCellResolution>,
}

impl Branch {
    fn try_clone(&self) -> Result<Self, TemporalError> {
        Ok(Self {
            phase: self.phase,
            work: try_clone_vec(&self.work)?,
            next: try_clone_vec(&self.next)?,
            discharged: try_clone_vec(&self.discharged)?,
            history: clone_history(&self.history)?,
            truth: try_clone_vec(&self.truth)?,
            guesses: try_clone_vec(&self.guesses)?,
            resolutions: try_clone_vec(&self.resolutions)?,
        })
    }
}

pub(super) struct LiveProgress<'p, 'v, 'a, E> {
    program: &'p TemporalProgram,
    plan: &'p TemporalLiveness,
    visit: TemporalVisit<'v>,
    atoms: &'v mut VisitAtoms<'a, E>,
    limits: TemporalLimits,
    cancelled: &'v dyn TemporalCancellation,
    work: u64,
}

impl<'p, 'v, 'a, E> LiveProgress<'p, 'v, 'a, E> {
    pub(super) fn new(
        program: &'p TemporalProgram,
        plan: &'p TemporalLiveness,
        visit: TemporalVisit<'v>,
        atoms: &'v mut VisitAtoms<'a, E>,
        limits: TemporalLimits,
        cancelled: &'v dyn TemporalCancellation,
    ) -> Self {
        Self {
            program,
            plan,
            visit,
            atoms,
            limits,
            cancelled,
            work: 0,
        }
    }

    pub(super) fn run(
        mut self,
        previous: Option<&TemporalLiveState>,
    ) -> ReadResult<Vec<TemporalLiveTransition>, E> {
        self.tick()?;
        let counted = previous.is_some()
            && (self.plan.scope.context.distance == DistanceMode::Position
                || self.visit.counted_edge);
        let mut initial = Branch {
            phase: previous.map_or_else(
                || match self.plan.scope.context.activation {
                    TemporalActivationMode::Origin => LivePhase::Origin,
                    TemporalActivationMode::Each => LivePhase::Waiting,
                },
                |state| state.phase,
            ),
            work: Vec::new(),
            next: Vec::new(),
            discharged: Vec::new(),
            history: Vec::new(),
            truth: Vec::new(),
            guesses: Vec::new(),
            resolutions: Vec::new(),
        };
        if let Some(state) = previous {
            initial.history = clone_history(&state.history)?;
            for &assertion in state.assertions.iter().rev() {
                let mut task = self.program.live_task(assertion)?;
                if counted {
                    task.expired = task.end == Some(0);
                    if !task.expired {
                        task = temporal_continuation(task, 1);
                    }
                }
                append(
                    &mut initial.work,
                    Work {
                        task,
                        history: assertion.history,
                    },
                )?;
            }
        }

        let histories = self.sample_history(initial, previous.is_none(), counted)?;
        let mut stack = Vec::new();
        for mut branch in histories.into_iter().rev() {
            if branch.phase == LivePhase::Waiting && self.visit.active {
                let mut selected = branch.try_clone()?;
                selected.phase = LivePhase::Active;
                self.push_root(&mut selected)?;
                self.push_branch(&mut stack, branch)?;
                self.push_branch(&mut stack, selected)?;
            } else {
                if previous.is_none() && branch.phase == LivePhase::Origin {
                    self.push_root(&mut branch)?;
                }
                self.push_branch(&mut stack, branch)?;
            }
        }
        let mut results = Vec::new();
        let mut marks = 0usize;
        while let Some(mut branch) = stack.pop() {
            self.tick()?;
            if let Some(work) = branch.work.pop() {
                self.expand(work, branch, &mut stack)?;
            } else {
                let transition = self.finish(branch)?;
                if !results.contains(&transition) {
                    marks = marks
                        .checked_add(transition.marks.len())
                        .ok_or(TemporalError::CountOverflow)?;
                    if marks as u128 > u128::from(self.limits.max_marks) {
                        return Err(TemporalError::MarkLimit.into());
                    }
                    self.push_branch(&mut results, transition)?;
                }
            }
        }
        check_cancellation(Some(self.cancelled), self.work)?;
        Ok(results)
    }

    fn tick(&mut self) -> Result<(), TemporalError> {
        check_cancellation(Some(self.cancelled), self.work)?;
        if self.work >= self.limits.max_work {
            return Err(TemporalError::WorkLimit);
        }
        self.work += 1;
        Ok(())
    }

    fn push_branch<T>(&self, branches: &mut Vec<T>, branch: T) -> Result<(), TemporalError> {
        if branches.len() as u128 >= u128::from(self.limits.max_states) {
            return Err(TemporalError::StateLimit);
        }
        append(branches, branch)
    }

    fn push_root(&self, branch: &mut Branch) -> Result<(), TemporalError> {
        self.require(branch, self.plan.root, true, None)
    }

    fn require(
        &self,
        branch: &mut Branch,
        row: u64,
        positive: bool,
        history: Option<LiveHistoryOwner>,
    ) -> Result<(), TemporalError> {
        let task = self.program.task(row, positive)?;
        append(&mut branch.work, Work { task, history })
    }

    fn sample_history(
        &mut self,
        initial: Branch,
        first: bool,
        counted: bool,
    ) -> ReadResult<Vec<Branch>, E> {
        let mut branches = Vec::new();
        self.push_branch(&mut branches, initial)?;
        for (index, &(occurrence, plan)) in self.plan.past.iter().enumerate() {
            let mut updated = Vec::new();
            for branch in branches {
                let branches = if first {
                    self.start_past(branch, occurrence, plan)?
                } else {
                    super::super::singleton(branch)?
                };
                for branch in branches {
                    let left_owner = LiveHistoryOwner {
                        past: occurrence,
                        operand: 0,
                    };
                    let right_owner = LiveHistoryOwner {
                        past: occurrence,
                        operand: 1,
                    };
                    for (branch, left) in
                        self.sample_operand(branch, plan.left, left_owner, false, 0)?
                    {
                        let right_branches = match (plan.right, left) {
                            (Some(right), _) if right == plan.left => {
                                super::super::singleton((branch, left))?
                            }
                            (Some(right), _) => {
                                self.sample_operand(branch, right, right_owner, false, 0)?
                            }
                            (None, _) => super::super::singleton((branch, left))?,
                        };
                        for (mut branch, right) in right_branches {
                            let value = match (left, right) {
                                (Some(left), Some(right)) => {
                                    let used = branch
                                        .history
                                        .iter()
                                        .enumerate()
                                        .filter(|(other, _)| *other != index)
                                        .map(|(_, (_, memory))| memory.retained_regions())
                                        .try_fold(0usize, usize::checked_add)
                                        .ok_or(TemporalError::CountOverflow)?;
                                    let max = usize::try_from(self.limits.max_past_positions)
                                        .unwrap_or(usize::MAX)
                                        .checked_sub(used)
                                        .ok_or(TemporalError::PastMemoryLimit)?;
                                    Some(
                                        branch.history[index]
                                            .1
                                            .advance(plan, counted, left, right, max)?,
                                    )
                                }
                                _ => None,
                            };
                            append(&mut branch.truth, value)?;
                            self.push_branch(&mut updated, branch)?;
                        }
                    }
                }
            }
            branches = updated;
        }
        Ok(branches)
    }

    fn start_past(
        &mut self,
        branch: Branch,
        occurrence: LiveOccurrence,
        plan: TemporalPastPlan,
    ) -> ReadResult<Vec<Branch>, E> {
        if plan.interval.end.is_none() || plan.interval.end == Some(0) {
            let mut branch = branch;
            append(
                &mut branch.history,
                (occurrence, LivePastMemory::initial(plan, false, false)),
            )?;
            return super::super::singleton(branch).map_err(Into::into);
        }
        let mut initialized = Vec::new();
        let left_owner = LiveHistoryOwner {
            past: occurrence,
            operand: 0,
        };
        let right_owner = LiveHistoryOwner {
            past: occurrence,
            operand: 1,
        };
        let left_branches = match plan.false_left {
            Some(value) => super::super::singleton((branch, Some(value)))?,
            None => self.sample_operand(branch, plan.left, left_owner, true, 0)?,
        };
        for (branch, left) in left_branches {
            let right_branches = match (plan.right, plan.false_right) {
                (_, Some(value)) => super::super::singleton((branch, Some(value)))?,
                (Some(right), None) if right != plan.left => {
                    self.sample_operand(branch, right, right_owner, true, 0)?
                }
                _ => super::super::singleton((branch, left))?,
            };
            for (mut branch, right) in right_branches {
                let (Some(left), Some(right)) = (left, right) else {
                    return Err(TemporalError::InvalidProgramRow.into());
                };
                append(
                    &mut branch.history,
                    (occurrence, LivePastMemory::initial(plan, left, right)),
                )?;
                self.push_branch(&mut initialized, branch)?;
            }
        }
        Ok(initialized)
    }

    fn sample_operand(
        &mut self,
        mut branch: Branch,
        row: u64,
        owner: LiveHistoryOwner,
        virtual_sample: bool,
        depth: u32,
    ) -> ReadResult<Vec<(Branch, Option<bool>)>, E> {
        self.tick()?;
        if depth > crate::MAX_RECURSION_DEPTH {
            return Err(TemporalError::WorkLimit.into());
        }
        match self.program.live_formula(row)?.kind {
            Formula::True => super::super::singleton((branch, Some(true))).map_err(Into::into),
            Formula::False => super::super::singleton((branch, Some(false))).map_err(Into::into),
            Formula::Literal { slot, positive } if virtual_sample => {
                super::super::singleton((branch, Some(!positive))).map_err(Into::into)
            }
            Formula::Literal { slot, positive } => {
                let mut output = Vec::new();
                for (branch, reading) in self.literal_choices(branch, slot, positive, None)? {
                    self.push_branch(&mut output, (branch, reading))?;
                }
                Ok(output)
            }
            Formula::And { left, right } | Formula::Or { left, right } => {
                let and = matches!(self.program.live_formula(row)?.kind, Formula::And { .. });
                let mut output = Vec::new();
                for (branch, value) in
                    self.sample_operand(branch, left, owner, virtual_sample, depth + 1)?
                {
                    match value {
                        Some(value) if value == and => {
                            for result in self.sample_operand(
                                branch,
                                right,
                                owner,
                                virtual_sample,
                                depth + 1,
                            )? {
                                self.push_branch(&mut output, result)?;
                            }
                        }
                        _ => self.push_branch(&mut output, (branch, value))?,
                    }
                }
                Ok(output)
            }
            Formula::Future { .. }
            | Formula::Globally { .. }
            | Formula::Until { .. }
            | Formula::Release { .. } => {
                let occurrence = self.program.live_occurrence(row, true)?;
                if !virtual_sample {
                    if let Some(&(_, positive)) = branch
                        .guesses
                        .iter()
                        .find(|(source, _)| *source == occurrence.source)
                    {
                        let positive = positive == occurrence.positive;
                        self.require(&mut branch, row, positive, Some(owner))?;
                        return super::super::singleton((branch, Some(positive)))
                            .map_err(Into::into);
                    }
                }
                let mut chosen = branch.try_clone()?;
                self.assert_history(&mut chosen, row, owner, false, virtual_sample)?;
                self.assert_history(&mut branch, row, owner, true, virtual_sample)?;
                let mut output = Vec::new();
                self.push_branch(&mut output, (chosen, Some(false)))?;
                self.push_branch(&mut output, (branch, Some(true)))?;
                Ok(output)
            }
            _ => {
                let reading = self.past_value(&branch, row)?;
                super::super::singleton((branch, reading)).map_err(Into::into)
            }
        }
    }

    fn assert_history(
        &self,
        branch: &mut Branch,
        row: u64,
        owner: LiveHistoryOwner,
        positive: bool,
        virtual_sample: bool,
    ) -> Result<(), TemporalError> {
        let occurrence = self.program.live_occurrence(row, positive)?;
        if !virtual_sample {
            append(
                &mut branch.guesses,
                (occurrence.source, occurrence.positive),
            )?;
        }
        self.require(branch, row, positive, Some(owner))
    }

    fn past_value(&self, branch: &Branch, row: u64) -> Result<Option<bool>, TemporalError> {
        let occurrence = self.program.live_occurrence(row, true)?;
        let index = self
            .plan
            .past
            .binary_search_by_key(&occurrence, |(occurrence, _)| *occurrence)
            .map_err(|_| TemporalError::InvalidProgramRow)?;
        branch
            .truth
            .get(index)
            .copied()
            .ok_or(TemporalError::InvalidProgramRow)
    }

    fn literal_choices(
        &mut self,
        mut branch: Branch,
        slot: u64,
        positive: bool,
        required: Option<bool>,
    ) -> ReadResult<Vec<(Branch, Option<bool>)>, E> {
        let Some(cell) = self.program.read_atom(slot, self.visit, self.atoms)? else {
            return super::super::singleton((branch, None)).map_err(Into::into);
        };
        let (identity, missing) = match cell {
            AtomCell::Known(value) => {
                return super::super::singleton((branch, Some(value == positive)))
                    .map_err(Into::into);
            }
            AtomCell::Missing(identity) => (identity.value(), true),
            AtomCell::Conflicting(identity) => (identity.value(), false),
        };
        if let Some(existing) = branch
            .resolutions
            .iter()
            .find(|value| value.identity == identity)
            .copied()
        {
            if existing.missing != missing {
                return Err(TemporalError::InvalidProgramRow.into());
            }
            record_resolution_slot(
                &mut branch.resolutions,
                slot,
                identity,
                missing,
                existing.value,
            )?;
            return super::super::singleton((branch, Some(existing.value == positive)))
                .map_err(Into::into);
        }
        if let Some(required) = required {
            record_resolution_slot(
                &mut branch.resolutions,
                slot,
                identity,
                missing,
                required == positive,
            )?;
            return super::super::singleton((branch, Some(required))).map_err(Into::into);
        }
        let mut output = Vec::new();
        for truth in [false, true] {
            let mut alternative = branch.try_clone()?;
            record_resolution_slot(
                &mut alternative.resolutions,
                slot,
                identity,
                missing,
                truth == positive,
            )?;
            self.push_branch(&mut output, (alternative, Some(truth)))?;
        }
        Ok(output)
    }

    fn expand(
        &mut self,
        work: Work,
        mut branch: Branch,
        stack: &mut Vec<Branch>,
    ) -> ReadResult<(), E> {
        let task = work.task;
        let kind = self.program.live_formula(task.row)?.kind;
        let least = matches!(kind, Formula::Future { .. } | Formula::Until { .. }) == task.positive;
        if task.expired {
            if !least {
                self.push_branch(stack, branch)?;
            }
            return Ok(());
        }
        match kind {
            Formula::False | Formula::True => {
                if matches!(kind, Formula::True) == task.positive {
                    self.push_branch(stack, branch)?;
                }
            }
            Formula::Literal { slot, positive } => {
                for (branch, value) in
                    self.literal_choices(branch, slot, positive, Some(task.positive))?
                {
                    if value == Some(task.positive) {
                        self.push_branch(stack, branch)?;
                    }
                }
            }
            Formula::And { left, right } | Formula::Or { left, right } => {
                let conjunction = matches!(kind, Formula::And { .. }) == task.positive;
                if conjunction {
                    self.require(&mut branch, right, task.positive, work.history)?;
                } else {
                    let mut alternative = branch.try_clone()?;
                    self.require(&mut alternative, right, task.positive, work.history)?;
                    self.push_branch(stack, alternative)?;
                }
                self.require(&mut branch, left, task.positive, work.history)?;
                self.push_branch(stack, branch)?;
            }
            Formula::Future { operand, .. } | Formula::Globally { operand, .. } => {
                if least {
                    self.least(work, None, operand, branch, stack)?;
                } else {
                    if self.may_carry(task) {
                        self.carry(work, &mut branch)?;
                    }
                    if task.start == 0 {
                        self.require(&mut branch, operand, task.positive, work.history)?;
                    }
                    self.push_branch(stack, branch)?;
                }
            }
            Formula::Until { left, right, .. } | Formula::Release { left, right, .. } => {
                if least {
                    self.least(work, Some(left), right, branch, stack)?;
                } else {
                    if task.start == 0 {
                        self.require(&mut branch, right, task.positive, work.history)?;
                        if self.may_carry(task) {
                            let mut discharge = branch.try_clone()?;
                            self.require(&mut discharge, left, task.positive, work.history)?;
                            self.carry(work, &mut branch)?;
                            self.push_branch(stack, branch)?;
                            self.push_branch(stack, discharge)?;
                            return Ok(());
                        }
                    } else if self.may_carry(task) {
                        self.carry(work, &mut branch)?;
                    }
                    self.push_branch(stack, branch)?;
                }
            }
            Formula::Once { .. }
            | Formula::Historically { .. }
            | Formula::Since { .. }
            | Formula::Triggered { .. }
            | Formula::StrongPrevious { .. }
            | Formula::WeakPrevious { .. } => {
                if self.past_value(&branch, task.row)? == Some(task.positive) {
                    self.push_branch(stack, branch)?;
                }
            }
        }
        Ok(())
    }

    fn least(
        &self,
        work: Work,
        guard: Option<u64>,
        witness: u64,
        mut branch: Branch,
        stack: &mut Vec<Branch>,
    ) -> Result<(), TemporalError> {
        let task = work.task;
        if task.start == 0 {
            let mut fulfilled = branch.try_clone()?;
            self.require(&mut fulfilled, witness, task.positive, work.history)?;
            append(
                &mut fulfilled.discharged,
                self.program.live_occurrence(task.row, task.positive)?,
            )?;
            if self.may_carry(task) {
                self.carry(work, &mut branch)?;
                if let Some(guard) = guard {
                    self.require(&mut branch, guard, task.positive, work.history)?;
                }
                self.push_branch(stack, branch)?;
            }
            self.push_branch(stack, fulfilled)?;
        } else if self.may_carry(task) {
            self.carry(work, &mut branch)?;
            if let Some(guard) = guard {
                self.require(&mut branch, guard, task.positive, work.history)?;
            }
            self.push_branch(stack, branch)?;
        }
        Ok(())
    }

    fn may_carry(&self, task: TemporalTask) -> bool {
        task.end != Some(0) || self.plan.scope.context.distance == DistanceMode::Counted
    }

    fn carry(&self, work: Work, branch: &mut Branch) -> Result<(), TemporalError> {
        append(
            &mut branch.next,
            LiveAssertion {
                occurrence: self
                    .program
                    .live_occurrence(work.task.row, work.task.positive)?,
                interval: DiscreteInterval {
                    start: work.task.start,
                    end: work.task.end,
                },
                history: work.history,
            },
        )
    }

    fn finish(&self, mut branch: Branch) -> Result<TemporalLiveTransition, TemporalError> {
        branch.next.sort_unstable();
        branch.next.dedup();
        let mut accepting = Vec::new();
        let mut marks = Vec::new();
        accepting
            .try_reserve_exact(self.plan.acceptance.len())
            .map_err(|_| TemporalError::Allocation)?;
        marks
            .try_reserve_exact(
                self.plan
                    .acceptance
                    .len()
                    .saturating_add(branch.resolutions.len()),
            )
            .map_err(|_| TemporalError::Allocation)?;
        for (index, &set) in self.plan.acceptance.iter().enumerate() {
            let member = match set {
                LiveAcceptance::Activation => branch.phase != LivePhase::Waiting,
                LiveAcceptance::Least(occurrence) => {
                    branch.discharged.contains(&occurrence)
                        || !branch
                            .next
                            .iter()
                            .any(|assertion| assertion.occurrence == occurrence)
                }
            };
            accepting.push(member);
            marks.push(TemporalMark::Acceptance {
                obligation: u64::try_from(index).map_err(|_| TemporalError::CountOverflow)?,
                accepting: member,
            });
        }
        branch
            .resolutions
            .sort_unstable_by_key(|value| (value.slot, value.identity));
        marks.extend(
            branch
                .resolutions
                .into_iter()
                .map(|value| TemporalMark::CellResolution {
                    slot: value.slot,
                    identity: value.identity,
                    missing: value.missing,
                    value: value.value,
                }),
        );
        Ok(TemporalLiveTransition {
            state: TemporalLiveState {
                scope: self.plan.scope,
                phase: branch.phase,
                assertions: branch.next,
                history: branch.history,
                accepting,
            },
            marks,
        })
    }
}
