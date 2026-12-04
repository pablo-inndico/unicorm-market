use super::*;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrialDecision {
    Pending,
    Promote,
    Reject,
}
struct Pending {
    origin: UnixMicros,
    deadline: UnixMicros,
    active: TerminalEstimate,
    candidate: TerminalEstimate,
}
pub struct CandidateTrial {
    pub(super) parent: ModelLease,
    pub(super) candidate: Arc<BaselineEstimator>,
    sealed: UnixMicros,
    pending: Option<Pending>,
    last_deadline: Option<UnixMicros>,
    generation: Option<u64>,
    count: usize,
    active_mean: BasisPoints,
    candidate_mean: BasisPoints,
    covered: usize,
    completed: Option<UnixMicros>,
    failed: bool,
}
impl CandidateTrial {
    pub fn new(
        parent: ModelLease,
        candidate: Arc<BaselineEstimator>,
        sealed: UnixMicros,
    ) -> Result<Self, InputReason> {
        if !Arc::ptr_eq(parent.model.settings(), candidate.settings()) {
            return Err(InputReason::ForeignSettings);
        }
        parent
            .model
            .artifact()
            .validate_at(candidate.settings(), sealed)?;
        candidate
            .artifact()
            .validate_at(candidate.settings(), sealed)?;
        if candidate.manifest().identity.kind != BaselineModel::C1
            || candidate.manifest().admission.is_some()
        {
            return Err(InputReason::NotAdmitted);
        }
        Ok(Self {
            parent,
            candidate,
            sealed,
            pending: None,
            last_deadline: None,
            generation: None,
            count: 0,
            active_mean: 0.,
            candidate_mean: 0.,
            covered: 0,
            completed: None,
            failed: false,
        })
    }
    pub fn parent(&self) -> &ModelLease {
        &self.parent
    }
    pub fn candidate(&self) -> &Arc<BaselineEstimator> {
        &self.candidate
    }
    pub fn paired(&self) -> usize {
        self.count
    }
    pub fn completed_at(&self) -> Option<UnixMicros> {
        self.completed
    }
    pub fn means(&self) -> Option<(BasisPoints, BasisPoints)> {
        (self.count > 0).then_some((self.active_mean, self.candidate_mean))
    }
    pub fn pending_origin(&self) -> Option<UnixMicros> {
        self.pending.as_ref().map(|p| p.origin)
    }
    pub fn cancel(&mut self) {
        self.pending = None;
        self.failed = true;
    }
    pub fn begin(
        &mut self,
        x: [FeatureScalar; 6],
        at: UnixMicros,
        generation: u64,
    ) -> Result<(), InputReason> {
        self.begin_checked(x, at, generation, || at)
    }
    /// Runtime supplies its clock after inference; no delayed forecast is backdated.
    pub fn begin_checked(
        &mut self,
        x: [FeatureScalar; 6],
        at: UnixMicros,
        generation: u64,
        clock: impl FnOnce() -> UnixMicros,
    ) -> Result<(), InputReason> {
        if self.decision() != TrialDecision::Pending || self.pending.is_some() {
            return Err(InputReason::Capacity);
        }
        if at <= self.sealed || self.last_deadline.is_some_and(|end| at <= end) {
            return Err(InputReason::FutureInput);
        }
        if generation == 0 || self.generation.is_some_and(|g| g != generation) {
            self.cancel();
            return Err(InputReason::GenerationChanged);
        }
        let active = self
            .parent
            .model
            .artifact()
            .shadow_estimate(
                &x[..self.parent.model.manifest().identity.kind.scalar_count()],
                at,
            )?
            .terminal;
        let candidate = self.candidate.artifact().shadow_estimate(&x, at)?.terminal;
        let deadline = at
            .checked_add(self.candidate.settings().candidate().operation_horizon_us)
            .ok_or(InputReason::OutOfRange)?;
        let issued = clock();
        let elapsed = issued.checked_sub(at).ok_or(InputReason::FutureInput)?;
        if issued >= deadline
            || elapsed
                > self
                    .candidate
                    .settings()
                    .operation_profile()
                    .policy
                    .decision_cadence_us
        {
            return Err(InputReason::Stale);
        }
        self.generation = Some(generation);
        self.pending = Some(Pending {
            origin: at,
            deadline,
            active,
            candidate,
        });
        Ok(())
    }
    pub fn complete(
        &mut self,
        origin: UnixMicros,
        y: BasisPoints,
        endpoint_observed: UnixMicros,
        now: UnixMicros,
        generation: u64,
    ) -> Result<(), InputReason> {
        let p = self.pending.as_ref().ok_or(InputReason::MissingInput)?;
        if p.origin != origin
            || now < p.deadline
            || endpoint_observed > p.deadline
            || endpoint_observed < origin
        {
            return Err(InputReason::FutureInput);
        }
        if self.generation != Some(generation) {
            self.cancel();
            return Err(InputReason::GenerationChanged);
        }
        let a = score_terminal_return(y, p.active)?;
        let c = score_terminal_return(y, p.candidate)?;
        let count = self.count + 1;
        let a_mean = self.active_mean * ((count - 1) as f64 / count as f64)
            + a.mean_pinball_bps / count as f64;
        let c_mean = self.candidate_mean * ((count - 1) as f64 / count as f64)
            + c.mean_pinball_bps / count as f64;
        if !a_mean.is_finite() || !c_mean.is_finite() {
            self.cancel();
            return Err(InputReason::NonFinite);
        }
        self.last_deadline = Some(p.deadline);
        self.active_mean = a_mean;
        self.candidate_mean = c_mean;
        self.count = count;
        self.covered += usize::from(c.covered);
        self.pending = None;
        if self.count
            == self
                .candidate
                .settings()
                .candidate()
                .adaptive_model
                .minimum_pairs
        {
            self.completed = Some(now);
        }
        Ok(())
    }
    pub fn decision(&self) -> TrialDecision {
        if self.failed {
            return TrialDecision::Reject;
        }
        if self.completed.is_none() {
            return TrialDecision::Pending;
        }
        let coverage = self.covered as f64 / self.count as f64;
        if self.active_mean > 0.
            && self.candidate_mean <= self.active_mean * 0.99
            && (0.75..=0.85).contains(&coverage)
        {
            TrialDecision::Promote
        } else {
            TrialDecision::Reject
        }
    }
}
