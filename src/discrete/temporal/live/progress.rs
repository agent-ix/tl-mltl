//! Visit-local expansion of a finite liveness configuration.

use super::*;
use crate::discrete::temporal::{record_resolution_slot, TemporalFormulaKind as Formula};

#[derive(Clone, Copy, Eq, PartialEq)]
struct Work {
    task: TemporalTask,
    history: Option<LiveHistoryOwner>,
}

#[derive(Clone, Copy)]
struct VirtualFact {
    owner: LiveOccurrence,
    oldest: u64,
    operands: [Option<bool>; 2],
}

fn apply_truth(transform: HistoryTransform, prior: Option<bool>) -> Option<bool> {
    match transform {
        HistoryTransform::Carry => prior,
        HistoryTransform::Reject => Some(false),
        HistoryTransform::Witness => Some(true),
    }
}

struct Branch {
    phase: LivePhase,
    work: Vec<Work>,
    next: Vec<LiveAssertion>,
    discharged: Vec<(LiveOccurrence, Option<LiveHistoryOwner>)>,
    history: Vec<(LiveOccurrence, LivePastMemory)>,
    truth: Vec<Option<bool>>,
    virtual_facts: Vec<VirtualFact>,
    guesses: Vec<(u64, bool)>,
    resolutions: Vec<TemporalCellResolution>,
    correlations: Vec<LiveCellChoice>,
}

impl Branch {
    fn empty(phase: LivePhase) -> Self {
        Self {
            phase,
            work: Vec::new(),
            next: Vec::new(),
            discharged: Vec::new(),
            history: Vec::new(),
            truth: Vec::new(),
            virtual_facts: Vec::new(),
            guesses: Vec::new(),
            resolutions: Vec::new(),
            correlations: Vec::new(),
        }
    }

    fn try_clone(&self) -> Result<Self, TemporalError> {
        Ok(Self {
            phase: self.phase,
            work: try_clone_vec(&self.work)?,
            next: try_clone_vec(&self.next)?,
            discharged: try_clone_vec(&self.discharged)?,
            history: clone_history(&self.history)?,
            truth: try_clone_vec(&self.truth)?,
            virtual_facts: try_clone_vec(&self.virtual_facts)?,
            guesses: try_clone_vec(&self.guesses)?,
            resolutions: try_clone_vec(&self.resolutions)?,
            correlations: try_clone_vec(&self.correlations)?,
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
        let mut initial = Branch::empty(previous.map_or_else(
            || match self.plan.scope.context.activation {
                TemporalActivationMode::Origin => LivePhase::Origin,
                TemporalActivationMode::Each => LivePhase::Waiting,
            },
            |state| state.phase,
        ));
        if let Some(state) = previous {
            initial.history = clone_history(&state.history)?;
            initial.correlations = try_clone_vec(&state.correlations)?;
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
                if previous.is_none() && branch.phase == LivePhase::Origin && self.visit.active {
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
                self.expand(work, branch, &mut stack, None, 0)?;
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
        let positional = self.plan.scope.context.distance == DistanceMode::Position;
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
                        self.sample_operand(branch, plan.left, left_owner, None, 0)?
                    {
                        let right_branches = match (plan.right, left) {
                            (Some(right), _) if right == plan.left => {
                                super::super::singleton((branch, left))?
                            }
                            (Some(right), _) => {
                                self.sample_operand(branch, right, right_owner, None, 0)?
                            }
                            (None, _) => super::super::singleton((branch, left))?,
                        };
                        for (mut branch, right) in right_branches {
                            let value = match (left, right) {
                                _ if branch.virtual_facts.iter().any(|fact| {
                                    fact.owner == occurrence && fact.operands.contains(&None)
                                }) =>
                                {
                                    Self::virtual_gap_truth(
                                        &branch.virtual_facts,
                                        occurrence,
                                        plan,
                                        left,
                                        right,
                                    )
                                }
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
                                            .advance(plan, counted, positional, left, right, max)?,
                                    )
                                }
                                _ => branch.history[index]
                                    .1
                                    .partial_value(plan, counted, positional, left, right)?,
                            };
                            append(&mut branch.truth, value)?;
                            branch.virtual_facts.clear();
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
        let mut branch = branch;
        let positional = self.plan.scope.context.distance == DistanceMode::Position;
        let left = self.virtual_constant(plan.left, plan.false_left)?;
        let right = match plan.right {
            Some(row) => self.virtual_constant(row, plan.false_right)?,
            None => left,
        };
        let virtual_truths = left.zip(right);
        if let Some((left, right)) = virtual_truths.or_else(|| {
            (plan.interval.end.is_none() || plan.interval.end == Some(0)).then_some((false, false))
        }) {
            append(
                &mut branch.history,
                (
                    occurrence,
                    LivePastMemory::initial(plan, left, right, positional)?,
                ),
            )?;
            return super::super::singleton(branch).map_err(Into::into);
        }
        let mut memory = LivePastMemory::initial(plan, false, false, positional)?;
        memory.clear_virtual();
        let index = branch.history.len();
        append(&mut branch.history, (occurrence, memory))?;
        let mut branches = super::super::singleton(branch)?;
        let oldest = plan.interval.end.ok_or(TemporalError::InvalidProgramRow)?;
        let mut age = oldest.min(u64::try_from(self.threshold(plan)?).unwrap_or(u64::MAX));
        let mut through = oldest;
        while age != 0 {
            self.tick()?;
            let mut updated = Vec::new();
            for branch in branches {
                let left_owner = LiveHistoryOwner {
                    past: occurrence,
                    operand: 0,
                };
                let right_owner = LiveHistoryOwner {
                    past: occurrence,
                    operand: 1,
                };
                for (branch, left) in self.boundary_operand(branch, plan.left, left_owner, age)? {
                    let rights = match plan.right {
                        Some(row) if row != plan.left => {
                            self.boundary_operand(branch, row, right_owner, age)?
                        }
                        _ => super::super::singleton((branch, left))?,
                    };
                    for (mut settled, right) in rights {
                        if let (Some(left), Some(right)) = (left, right) {
                            settled.history[index]
                                .1
                                .seed_virtual(plan, age, through, left, right, positional)?;
                            self.check_history_limit(&settled.history)?;
                        }
                        append(
                            &mut settled.virtual_facts,
                            VirtualFact {
                                owner: occurrence,
                                oldest: through,
                                operands: [left, right],
                            },
                        )?;
                        self.push_branch(&mut updated, settled)?;
                    }
                }
            }
            branches = updated;
            age -= 1;
            through = age;
        }
        Ok(branches)
    }

    fn boundary_operand(
        &mut self,
        branch: Branch,
        row: u64,
        owner: LiveHistoryOwner,
        age: u64,
    ) -> ReadResult<Vec<(Branch, Option<bool>)>, E> {
        let prior = branch.work.len();
        let blocked = self.atoms.blocked_reads();
        let mut output = Vec::new();
        for (mut entered, value) in
            self.sample_operand(branch.try_clone()?, row, owner, Some(u128::from(age)), 0)?
        {
            let other_work = try_clone_vec(&entered.work[..prior])?;
            entered.work.drain(..prior);
            for settled in self.settle_sample(entered, &other_work, 0)? {
                self.push_branch(&mut output, (settled, value))?;
            }
        }
        if self.atoms.blocked_reads() != blocked {
            self.push_branch(&mut output, (branch, None))?;
        }
        Ok(output)
    }

    fn virtual_gap_truth(
        facts: &[VirtualFact],
        owner: LiveOccurrence,
        plan: TemporalPastPlan,
        left: Option<bool>,
        right: Option<bool>,
    ) -> Option<bool> {
        use super::super::TemporalPastKind::{StrongPrevious, WeakPrevious};
        let virtual_facts = || {
            facts
                .iter()
                .filter(|fact| fact.owner == owner && fact.oldest >= plan.interval.start)
        };
        if matches!(plan.kind, StrongPrevious | WeakPrevious) {
            return virtual_facts().last().and_then(|fact| fact.operands[0]);
        }
        let mut older = Some(false);
        for fact in virtual_facts() {
            older = Self::partial_recurrence(plan, fact.operands, older);
        }
        if plan.interval.start != 0 {
            return older.map(|value| past::dual_result(plan.kind, value));
        }
        Self::partial_recurrence(plan, [left, right], older)
            .map(|value| past::dual_result(plan.kind, value))
    }

    fn partial_recurrence(
        plan: TemporalPastPlan,
        [left, right]: [Option<bool>; 2],
        older: Option<bool>,
    ) -> Option<bool> {
        let distinct = plan.right.is_some_and(|row| row != plan.left);
        let mut agreed = None;
        for left_value in [false, true]
            .into_iter()
            .filter(|value| left.is_none_or(|left| left == *value))
        {
            for right_value in [false, true].into_iter().filter(|value| {
                right.is_none_or(|right| right == *value) && (distinct || left_value == *value)
            }) {
                let value =
                    apply_truth(past::transform(plan.kind, left_value, right_value), older)?;
                if agreed.is_some_and(|agreed| agreed != value) {
                    return None;
                }
                agreed = Some(value);
            }
        }
        agreed
    }

    fn sample_operand(
        &mut self,
        branch: Branch,
        row: u64,
        owner: LiveHistoryOwner,
        virtual_age: Option<u128>,
        depth: u32,
    ) -> ReadResult<Vec<(Branch, Option<bool>)>, E> {
        self.tick()?;
        if depth > crate::MAX_RECURSION_DEPTH {
            return Err(TemporalError::WorkLimit.into());
        }
        if virtual_age.is_some() {
            if let Some(value) = self.virtual_constant(row, None)? {
                return super::super::singleton((branch, Some(value))).map_err(Into::into);
            }
        }
        match self.program.live_formula(row)?.kind {
            Formula::True => super::super::singleton((branch, Some(true))).map_err(Into::into),
            Formula::False => super::super::singleton((branch, Some(false))).map_err(Into::into),
            Formula::Literal { positive, .. } if virtual_age.is_some() => {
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
                    self.sample_operand(branch, left, owner, virtual_age, depth + 1)?
                {
                    match value {
                        Some(value) if value == and => {
                            for result in
                                self.sample_operand(branch, right, owner, virtual_age, depth + 1)?
                            {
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
                if let Some(age) = virtual_age {
                    return self.virtual_future(branch, row, owner, age, depth + 1);
                }
                let known = branch
                    .guesses
                    .iter()
                    .find(|(source, _)| *source == occurrence.source)
                    .map(|(_, positive)| *positive == occurrence.positive);
                let blocked = self.atoms.blocked_reads();
                let mut output = Vec::new();
                for value in [false, true]
                    .into_iter()
                    .filter(|&value| known.is_none_or(|known| known == value))
                {
                    let mut entered = branch.try_clone()?;
                    let occurrence = self.program.live_occurrence(row, value)?;
                    if known.is_none() {
                        append(
                            &mut entered.guesses,
                            (occurrence.source, occurrence.positive),
                        )?;
                    }
                    let other_work = std::mem::take(&mut entered.work);
                    self.require(&mut entered, row, value, Some(owner))?;
                    for settled in self.settle_sample(entered, &other_work, depth + 1)? {
                        self.push_branch(&mut output, (settled, Some(value)))?;
                    }
                }
                if self.atoms.blocked_reads() != blocked {
                    self.push_branch(&mut output, (branch, None))?;
                }
                Ok(output)
            }
            _ => {
                if let Some(age) = virtual_age {
                    return self.virtual_past(branch, row, age, depth + 1);
                }
                let reading = self.past_value(&branch, row)?;
                super::super::singleton((branch, reading)).map_err(Into::into)
            }
        }
    }

    fn settle_sample(
        &mut self,
        entered: Branch,
        other_work: &[Work],
        depth: u32,
    ) -> ReadResult<Vec<Branch>, E> {
        let mut stack = super::super::singleton(entered)?;
        let mut results = Vec::new();
        while let Some(mut branch) = stack.pop() {
            self.tick()?;
            if let Some(task) = branch.work.pop() {
                self.expand(task, branch, &mut stack, None, depth + 1)?;
            } else {
                branch.work = try_clone_vec(other_work)?;
                self.push_branch(&mut results, branch)?;
            }
        }
        Ok(results)
    }

    fn threshold(&self, plan: TemporalPastPlan) -> Result<u128, TemporalError> {
        let get = |row: u64| {
            self.plan
                .virtual_thresholds
                .get(row as usize)
                .copied()
                .ok_or(TemporalError::InvalidProgramRow)
        };
        let left = get(plan.left)?;
        Ok(match plan.right {
            Some(row) => left.max(get(row)?),
            None => left,
        })
    }

    fn virtual_constant(
        &self,
        row: u64,
        before_origin: Option<bool>,
    ) -> Result<Option<bool>, TemporalError> {
        Ok(self
            .plan
            .constants
            .get(row as usize)
            .copied()
            .ok_or(TemporalError::InvalidProgramRow)?
            .or(before_origin))
    }

    fn check_history_limit(
        &self,
        history: &[(LiveOccurrence, LivePastMemory)],
    ) -> Result<(), TemporalError> {
        let regions = history
            .iter()
            .map(|(_, memory)| memory.retained_regions())
            .try_fold(0usize, usize::checked_add)
            .ok_or(TemporalError::CountOverflow)?;
        if regions as u128 > u128::from(self.limits.max_past_positions) {
            return Err(TemporalError::PastMemoryLimit);
        }
        Ok(())
    }

    fn virtual_operands(
        &mut self,
        branch: Branch,
        plan: TemporalPastPlan,
        occurrence: LiveOccurrence,
        age: u128,
        depth: u32,
    ) -> ReadResult<Vec<(Branch, bool, bool)>, E> {
        let left_owner = LiveHistoryOwner {
            past: occurrence,
            operand: 0,
        };
        let right_owner = LiveHistoryOwner {
            past: occurrence,
            operand: 1,
        };
        let mut output = Vec::new();
        let left_static = self.virtual_constant(plan.left, plan.false_left)?;
        let right_static = match plan.right {
            Some(row) => self.virtual_constant(row, plan.false_right)?,
            None => left_static,
        };
        match (left_static, plan.right, right_static) {
            (Some(left), _, Some(right)) => {
                return super::super::singleton((branch, left, right)).map_err(Into::into);
            }
            (Some(left), None, _) => {
                return super::super::singleton((branch, left, left)).map_err(Into::into);
            }
            _ => {}
        }
        let left_values = match left_static {
            Some(value) => super::super::singleton((branch, Some(value)))?,
            None => self.sample_operand(branch, plan.left, left_owner, Some(age), depth + 1)?,
        };
        for (branch, left) in left_values {
            let left = left.ok_or(TemporalError::InvalidProgramRow)?;
            let rights = match (plan.right, right_static) {
                (_, Some(right)) => super::super::singleton((branch, Some(right)))?,
                (Some(right), None) if right != plan.left => {
                    self.sample_operand(branch, right, right_owner, Some(age), depth + 1)?
                }
                _ => super::super::singleton((branch, Some(left)))?,
            };
            for (branch, right) in rights {
                self.push_branch(
                    &mut output,
                    (branch, left, right.ok_or(TemporalError::InvalidProgramRow)?),
                )?;
            }
        }
        Ok(output)
    }

    fn virtual_past(
        &mut self,
        branch: Branch,
        row: u64,
        age: u128,
        depth: u32,
    ) -> ReadResult<Vec<(Branch, Option<bool>)>, E> {
        use super::super::TemporalPastKind::{StrongPrevious, WeakPrevious};
        if let Some(value) = super::super::false_completion(&self.program.rows, row, 0)
            .map_err(|_| TemporalError::InvalidProgramRow)?
        {
            return super::super::singleton((branch, Some(value))).map_err(Into::into);
        }
        let requested = self.program.live_occurrence(row, true)?;
        let (occurrence, plan) = self
            .plan
            .past
            .iter()
            .find(|(known, _)| known.source == requested.source)
            .copied()
            .ok_or(TemporalError::InvalidProgramRow)?;
        if matches!(plan.kind, StrongPrevious | WeakPrevious) {
            let mut readings = self.sample_operand(
                branch,
                plan.left,
                LiveHistoryOwner {
                    past: occurrence,
                    operand: 0,
                },
                Some(age.checked_add(1).ok_or(TemporalError::CountOverflow)?),
                depth + 1,
            )?;
            for (_, reading) in &mut readings {
                *reading = reading.map(|value| value ^ (requested.positive != occurrence.positive));
            }
            return Ok(readings);
        }
        let youngest = u128::from(plan.interval.start);
        let stationary = self.threshold(plan)?.saturating_sub(age).max(youngest);
        let mut oldest = plan
            .interval
            .end
            .map_or(stationary, |end| stationary.min(u128::from(end)));
        let mut branches = super::super::singleton((branch, false))?;
        loop {
            self.tick()?;
            let mut next = Vec::new();
            for (branch, older) in branches {
                for (branch, left, right) in self.virtual_operands(
                    branch,
                    plan,
                    occurrence,
                    age.checked_add(oldest)
                        .ok_or(TemporalError::CountOverflow)?,
                    depth + 1,
                )? {
                    let value = past::transform(plan.kind, left, right).apply(older);
                    self.push_branch(&mut next, (branch, value))?;
                }
            }
            branches = next;
            if oldest == youngest {
                break;
            }
            oldest -= 1;
        }
        let mut results = Vec::new();
        for (branch, value) in branches {
            self.push_branch(
                &mut results,
                (
                    branch,
                    Some(
                        past::dual_result(plan.kind, value)
                            ^ (requested.positive != occurrence.positive),
                    ),
                ),
            )?;
        }
        Ok(results)
    }

    fn virtual_future(
        &mut self,
        branch: Branch,
        row: u64,
        owner: LiveHistoryOwner,
        age: u128,
        depth: u32,
    ) -> ReadResult<Vec<(Branch, Option<bool>)>, E> {
        let threshold = self
            .plan
            .virtual_thresholds
            .get(row as usize)
            .copied()
            .ok_or(TemporalError::InvalidProgramRow)?;
        let mut output = Vec::new();
        for positive in [false, true] {
            let mut virtual_branch = Branch::empty(LivePhase::Origin);
            self.require(&mut virtual_branch, row, positive, Some(owner))?;
            let mut wave = super::super::singleton(virtual_branch)?;
            let mut remaining = age.min(threshold);
            while remaining != 0 && !wave.is_empty() {
                self.tick()?;
                let mut next = Vec::new();
                while let Some(mut part) = wave.pop() {
                    self.tick()?;
                    if let Some(work) = part.work.pop() {
                        self.expand(work, part, &mut wave, Some(remaining), depth + 1)?;
                        continue;
                    }
                    self.normalize(&mut part.next)?;
                    for &assertion in part.next.iter().rev() {
                        let task = self.program.live_task(assertion)?;
                        append(
                            &mut part.work,
                            Work {
                                task: temporal_continuation(task, 1),
                                history: assertion.history,
                            },
                        )?;
                    }
                    part.next.clear();
                    part.discharged.clear();
                    if !next.iter().any(|known: &Branch| known.work == part.work) {
                        self.push_branch(&mut next, part)?;
                    }
                }
                next.reverse();
                wave = next;
                remaining -= 1;
            }
            for part in wave.into_iter().rev() {
                let mut result = branch.try_clone()?;
                result
                    .work
                    .try_reserve(part.work.len())
                    .map_err(|_| TemporalError::Allocation)?;
                result.work.extend(part.work);
                self.push_branch(&mut output, (result, Some(positive)))?;
            }
        }
        Ok(output)
    }

    fn past_value(&self, branch: &Branch, row: u64) -> Result<Option<bool>, TemporalError> {
        let occurrence = self.program.live_occurrence(row, true)?;
        let index = self
            .plan
            .past
            .binary_search_by_key(&occurrence.source, |(occurrence, _)| occurrence.source)
            .map_err(|_| TemporalError::InvalidProgramRow)?;
        let truth = branch
            .truth
            .get(index)
            .copied()
            .ok_or(TemporalError::InvalidProgramRow)?;
        let stored = self.plan.past[index].0;
        Ok(truth.map(|value| value ^ (occurrence.positive != stored.positive)))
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
        let known = branch
            .resolutions
            .iter()
            .find(|value| value.identity == identity)
            .map(|choice| (choice.missing, choice.value))
            .or_else(|| {
                branch
                    .correlations
                    .binary_search_by_key(&identity, |choice| choice.identity.value())
                    .ok()
                    .map(|index| {
                        let choice = branch.correlations[index];
                        (choice.missing, choice.value)
                    })
            });
        if let Some((known_missing, value)) = known {
            if known_missing != missing {
                return Err(TemporalError::InvalidProgramRow.into());
            }
            record_resolution_slot(&mut branch.resolutions, slot, identity, missing, value)?;
            return super::super::singleton((branch, Some(value == positive))).map_err(Into::into);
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
        virtual_age: Option<u128>,
        depth: u32,
    ) -> ReadResult<(), E> {
        if depth > crate::MAX_RECURSION_DEPTH {
            return Err(TemporalError::WorkLimit.into());
        }
        let task = work.task;
        let kind = self.program.live_formula(task.row)?.kind;
        let least = matches!(kind, Formula::Future { .. } | Formula::Until { .. }) == task.positive;
        let may_carry = task.end != Some(0)
            || (virtual_age.is_none() && self.plan.scope.context.distance == DistanceMode::Counted);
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
            Formula::Literal { positive, .. } if virtual_age.is_some() => {
                if positive != task.positive {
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
                    self.least(work, None, operand, may_carry, branch, stack)?;
                } else {
                    if may_carry {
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
                    self.least(work, Some(left), right, may_carry, branch, stack)?;
                } else {
                    if task.start == 0 {
                        self.require(&mut branch, right, task.positive, work.history)?;
                        if may_carry {
                            let mut discharge = branch.try_clone()?;
                            self.require(&mut discharge, left, task.positive, work.history)?;
                            self.carry(work, &mut branch)?;
                            self.push_branch(stack, branch)?;
                            self.push_branch(stack, discharge)?;
                            return Ok(());
                        }
                    } else if may_carry {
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
                if let Some(age) = virtual_age {
                    for (branch, value) in self.virtual_past(branch, task.row, age, depth + 1)? {
                        if value == Some(task.positive) {
                            self.push_branch(stack, branch)?;
                        }
                    }
                } else {
                    match self.past_value(&branch, task.row)? {
                        Some(value) if value == task.positive => self.push_branch(stack, branch)?,
                        None => self.atoms.use_blocked_sample()?,
                        _ => {}
                    }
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
        may_carry: bool,
        mut branch: Branch,
        stack: &mut Vec<Branch>,
    ) -> Result<(), TemporalError> {
        let task = work.task;
        if task.start == 0 {
            let mut fulfilled = branch.try_clone()?;
            self.require(&mut fulfilled, witness, task.positive, work.history)?;
            append(
                &mut fulfilled.discharged,
                (
                    self.program.live_occurrence(task.row, task.positive)?,
                    work.history,
                ),
            )?;
            if may_carry {
                self.carry(work, &mut branch)?;
                if let Some(guard) = guard {
                    self.require(&mut branch, guard, task.positive, work.history)?;
                }
                self.push_branch(stack, branch)?;
            }
            self.push_branch(stack, fulfilled)?;
        } else if may_carry {
            self.carry(work, &mut branch)?;
            self.push_branch(stack, branch)?;
        }
        Ok(())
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
        self.normalize(&mut branch.next)?;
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
                LiveAcceptance::Least(occurrence) => self.accepts(&branch, occurrence, None),
                LiveAcceptance::HistoryLeast { occurrence, owner } => {
                    self.accepts(&branch, occurrence, Some(owner))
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
        for value in &branch.resolutions {
            let identity = AtomCellIdentity::new(value.identity);
            if self.plan.recurring.binary_search(&identity).is_ok() {
                if let Err(index) = branch
                    .correlations
                    .binary_search_by_key(&identity, |choice| choice.identity)
                {
                    branch
                        .correlations
                        .try_reserve(1)
                        .map_err(|_| TemporalError::Allocation)?;
                    branch.correlations.insert(
                        index,
                        LiveCellChoice {
                            identity,
                            missing: value.missing,
                            value: value.value,
                        },
                    );
                }
            }
        }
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
                recurring: try_clone_vec(&self.plan.recurring)?,
                correlations: branch.correlations,
            },
            marks,
        })
    }

    fn accepts(
        &self,
        branch: &Branch,
        occurrence: LiveOccurrence,
        history: Option<LiveHistoryOwner>,
    ) -> bool {
        branch.discharged.contains(&(occurrence, history))
            || !branch
                .next
                .iter()
                .any(|assertion| assertion.occurrence == occurrence && assertion.history == history)
    }

    fn normalize(&self, assertions: &mut Vec<LiveAssertion>) -> Result<(), TemporalError> {
        assertions.sort_unstable_by_key(|fact| (fact.occurrence, fact.history, fact.interval));
        assertions.dedup();
        let mut retained = 0usize;
        for index in 0..assertions.len() {
            let assertion = assertions[index];
            let previous = retained.checked_sub(1).map(|index| &mut assertions[index]);
            if let Some(previous) = previous.filter(|prev| {
                prev.occurrence == assertion.occurrence
                    && prev.history == assertion.history
                    && prev.interval.start == 0
                    && assertion.interval.start == 0
                    && prev.interval.end.is_some()
                    && assertion.interval.end.is_some()
            }) {
                let task = self.program.live_task(assertion)?;
                if let Some(least) = self.plan.endpoint_subsumption[task.row as usize] {
                    // The sorted first endpoint is earliest; a greatest debt
                    // absorbs it into the later required extent.
                    if !least {
                        *previous = assertion;
                    }
                    continue;
                }
            }
            assertions[retained] = assertion;
            retained += 1;
        }
        assertions.truncate(retained);
        Ok(())
    }
}
