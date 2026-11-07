//! Fixed local evidence. No product settings, domain values or native resources.
use super::super::transport::SampledHttpRequest;
use super::error::ErrorDetail;
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering},
    },
    time::Instant,
};
#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub(in crate::sampled_worker) enum Phase {
    RequestBegin,
    Deadline,
    ResolverBuilderBegin,
    ResolverBuilderEnd,
    ResolverBuildBegin,
    ResolverBuildEnd,
    LookupBegin,
    LookupEnd,
    ClientBegin,
    ClientEnd,
    SendBegin,
    Headers,
    Outcome,
    ServerAccept,
    ServerHeaders,
    ServerReply,
    ServerExit,
    Cleanup,
}
pub(super) const COUNT: usize = Phase::Cleanup as usize + 1;
impl Phase {
    pub(super) const ALL: [Self; COUNT] = [
        Self::RequestBegin,
        Self::Deadline,
        Self::ResolverBuilderBegin,
        Self::ResolverBuilderEnd,
        Self::ResolverBuildBegin,
        Self::ResolverBuildEnd,
        Self::LookupBegin,
        Self::LookupEnd,
        Self::ClientBegin,
        Self::ClientEnd,
        Self::SendBegin,
        Self::Headers,
        Self::Outcome,
        Self::ServerAccept,
        Self::ServerHeaders,
        Self::ServerReply,
        Self::ServerExit,
        Self::Cleanup,
    ];
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Cohort {
    url: [u8; 256],
    len: usize,
    revision: u64,
    fingerprint: u64,
    generation: u64,
    sequence: u64,
    weight: u32,
}
impl Cohort {
    fn new(r: &SampledHttpRequest) -> Result<Self, &'static str> {
        if r.url.len() > 256 {
            return Err("cohort URL exceeds fixed capacity");
        }
        let mut url = [0; 256];
        url[..r.url.len()].copy_from_slice(r.url.as_bytes());
        Ok(Self {
            url,
            len: r.url.len(),
            revision: r.source_revision,
            fingerprint: r.source_fingerprint,
            generation: r.sampler_generation,
            sequence: r.request_sequence,
            weight: r.provider_weight,
        })
    }
    pub(super) fn matches(&self, r: &SampledHttpRequest) -> bool {
        Self::new(r).is_ok_and(|v| *self == v)
    }
}
pub(super) struct Recorder {
    origin: Instant,
    cohort: Cohort,
    stamps: [AtomicU64; COUNT],
    states: [AtomicU8; COUNT],
    flags: AtomicU32,
    detail: Mutex<ErrorDetail>,
    error_state: AtomicU8,
}
#[derive(Clone, Debug)]
pub(super) struct Snapshot {
    pub origin: Instant,
    pub cohort: Cohort,
    pub times: [Option<u64>; COUNT],
    pub states: [u8; COUNT],
    pub flags: u32,
    pub error_state: u8,
    pub detail: Option<ErrorDetail>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PairState {
    SkippedNumeric,
    Unentered,
    Interrupted,
    MissingInstrumentation,
    InvalidOrder,
    Complete,
}
impl Recorder {
    pub(super) fn new(origin: Instant, request: &SampledHttpRequest) -> Result<Self, &'static str> {
        Ok(Self {
            origin,
            cohort: Cohort::new(request)?,
            stamps: std::array::from_fn(|_| AtomicU64::new(0)),
            states: std::array::from_fn(|_| AtomicU8::new(0)),
            flags: AtomicU32::new(0),
            detail: Mutex::new(ErrorDetail::default()),
            error_state: AtomicU8::new(0),
        })
    }
    pub(super) fn claim(&self, request: &SampledHttpRequest) -> bool {
        let matched = self.cohort.matches(request);
        if !matched {
            self.flags.fetch_or(2, Ordering::Relaxed);
        }
        matched
    }
    pub(super) fn note_at(&self, phase: Phase, at: Instant) {
        if let Some(duration) = at.checked_duration_since(self.origin) {
            self.note_us(phase, duration.as_micros());
        } else {
            self.flags.fetch_or(4, Ordering::Relaxed);
        }
    }
    pub(super) fn note_us(&self, phase: Phase, at: u128) {
        let Ok(at) = u64::try_from(at) else {
            self.flags.fetch_or(4, Ordering::Relaxed);
            return;
        };
        let i = phase as usize;
        if self.states[i]
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            self.flags.fetch_or(1, Ordering::Relaxed);
            return;
        }
        self.stamps[i].store(at, Ordering::Relaxed);
        self.states[i].store(2, Ordering::Release);
    }
    pub(super) fn snapshot(&self) -> Snapshot {
        let states = std::array::from_fn(|i| self.states[i].load(Ordering::Acquire));
        let error_state = self.error_state.load(Ordering::Acquire);
        let detail = if error_state == 2 {
            match self.detail.try_lock() {
                Ok(v) => Some(v.clone()),
                Err(_) => {
                    self.flags.fetch_or(8, Ordering::Relaxed);
                    None
                }
            }
        } else {
            None
        };
        Snapshot {
            origin: self.origin,
            cohort: self.cohort.clone(),
            flags: self.flags.load(Ordering::Relaxed),
            states,
            error_state,
            detail,
            times: std::array::from_fn(|i| {
                (states[i] == 2).then(|| self.stamps[i].load(Ordering::Relaxed))
            }),
        }
    }
    pub(super) fn present(&self, phase: Phase) -> bool {
        self.states[phase as usize].load(Ordering::Acquire) == 2
    }
    pub(super) fn invalidate(&self, bit: u32) {
        self.flags.fetch_or(bit, Ordering::Relaxed);
    }
    pub(super) fn owns(&self, snapshot: &Snapshot) -> bool {
        self.origin == snapshot.origin && self.cohort == snapshot.cohort
    }
    pub(super) fn note_error(&self, error: &(dyn std::error::Error + 'static)) {
        use std::panic::{AssertUnwindSafe, catch_unwind};
        if self
            .error_state
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            self.flags.fetch_or(1, Ordering::Relaxed);
            return;
        }
        // Stream foreign formatting BEFORE acquiring the storage guard.
        let Ok(detail) = catch_unwind(AssertUnwindSafe(|| ErrorDetail::capture(error))) else {
            self.flags.fetch_or(32, Ordering::Relaxed);
            return;
        };
        if detail.format_error {
            self.flags.fetch_or(64, Ordering::Relaxed);
        }
        match self.detail.try_lock() {
            Ok(mut target) => {
                *target = detail;
                self.error_state.store(2, Ordering::Release);
            }
            Err(error) => {
                self.flags.fetch_or(
                    if matches!(error, std::sync::TryLockError::Poisoned(_)) {
                        16
                    } else {
                        8
                    },
                    Ordering::Relaxed,
                );
                self.error_state.store(3, Ordering::Release);
            }
        }
    }
    /// Fresh-local-state fault control, never called by the transport.
    pub(super) fn with_error_lock(&self, work: impl FnOnce()) {
        let _guard = self.detail.lock().unwrap();
        work();
    }
}
impl Snapshot {
    pub(super) fn pair_for_route(
        &self,
        begin: Phase,
        end: Phase,
        next: Phase,
        numeric: bool,
    ) -> PairState {
        let native = Phase::ResolverBuilderBegin as usize..=Phase::LookupEnd as usize;
        if numeric
            && [begin, end].iter().all(|&p| {
                native.contains(&(p as usize))
                    && self.states[p as usize] == 0
                    && self.times[p as usize].is_none()
            })
        {
            PairState::SkippedNumeric
        } else {
            self.pair(begin, end, next)
        }
    }
    pub(super) fn ordered(&self, phases: &[Phase]) -> bool {
        phases.windows(2).all(|p| {
            self.times[p[0] as usize]
                .zip(self.times[p[1] as usize])
                .is_some_and(|(a, b)| a <= b)
        })
    }
    pub(super) fn pair(&self, begin: Phase, end: Phase, next: Phase) -> PairState {
        if [begin, end].iter().any(|&p| self.states[p as usize] == 1) {
            return PairState::Interrupted;
        }
        match (
            self.times[begin as usize],
            self.times[end as usize],
            self.times[next as usize],
        ) {
            (Some(a), Some(b), next) if b < a || next.is_some_and(|n| n < b) => {
                PairState::InvalidOrder
            }
            (Some(_), Some(_), _) => PairState::Complete,
            (None, None, None) => PairState::Unentered,
            (Some(_), None, None) => PairState::Interrupted,
            _ => PairState::MissingInstrumentation,
        }
    }
    pub(super) fn complete(&self) -> bool {
        self.complete_for_route(false)
    }
    pub(super) fn complete_for_route(&self, numeric: bool) -> bool {
        self.flags == 0
            && self.states.iter().enumerate().all(|(i, &state)| {
                let skipped = numeric
                    && (Phase::ResolverBuilderBegin as usize..=Phase::LookupEnd as usize)
                        .contains(&i);
                (state, self.times[i].is_some()) == if skipped { (0, false) } else { (2, true) }
            })
            && match self.error_state {
                0 => self.detail.is_none(),
                2 => self
                    .detail
                    .as_ref()
                    .is_some_and(|v| !v.truncated && !v.format_error),
                _ => false,
            }
    }
}
