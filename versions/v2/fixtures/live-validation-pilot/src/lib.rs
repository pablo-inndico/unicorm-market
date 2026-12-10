//! Operational pilot state only. Operator telemetry never becomes predictive evidence.
use serde::Serialize;
use v2_runtime_core::*;
pub mod lifecycle;
pub mod transport;
pub const PILOT_US: DurationMicros = 900_000_000;
pub const MAX_SAMPLES: usize = 920;
pub const PILOT_BYTES: usize = 4 * 1024 * 1024;
#[derive(Clone, Debug, Serialize)]
pub struct Sample {
    pub observed_at_us: UnixMicros,
    pub revision: u64,
    pub fingerprint: u64,
    pub events: u64,
    pub canonical_revision: u64,
    pub generation: u64,
    pub sequence: u64,
    pub bid_levels: usize,
    pub ask_levels: usize,
    pub context_observed: u64,
    pub context_missing: u64,
    pub deadline_misses: u64,
    pub source_age_us: DurationMicros,
    pub canonical_p95_us: Option<DurationMicros>,
    pub end_to_end_p95_us: Option<DurationMicros>,
    pub streaming: bool,
    pub context_ready: bool,
    pub analysis_owned_bytes: Option<usize>,
    pub learner_requested_bytes: Option<usize>,
    pub mature: Option<usize>,
    pub pending: Option<usize>,
    pub excluded: Option<usize>,
}
impl Sample {
    pub fn empty(observed_at_us: UnixMicros, revision: u64, fingerprint: u64) -> Self {
        Self {
            observed_at_us,
            revision,
            fingerprint,
            events: 0,
            canonical_revision: 0,
            generation: 0,
            sequence: 0,
            bid_levels: 0,
            ask_levels: 0,
            context_observed: 0,
            context_missing: 0,
            deadline_misses: 0,
            source_age_us: 0,
            canonical_p95_us: None,
            end_to_end_p95_us: None,
            streaming: false,
            context_ready: false,
            analysis_owned_bytes: None,
            learner_requested_bytes: None,
            mature: None,
            pending: None,
            excluded: None,
        }
    }
}
pub fn pilot_candidate() -> SettingsCandidate {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.book_analysis.enabled = true;
    c.adaptive_model.enabled = true;
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c
}
pub struct Pilot {
    settings: SharedSettingsSnapshot,
    start_us: UnixMicros,
    deadline_us: UnixMicros,
    samples: Vec<Sample>,
}
impl Pilot {
    pub fn new(
        settings: SharedSettingsSnapshot,
        start_us: UnixMicros,
    ) -> Result<Self, &'static str> {
        let c = settings.candidate();
        if c.operation_horizon_us != 600_000_000
            || settings.pair().as_str() != "BTCUSDT"
            || c.dataset_policy.enabled
            || c.observation_policy.companion_recording_enabled
        {
            return Err("INCOMPATIBLE_SETTINGS");
        }
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(MAX_SAMPLES)
            .map_err(|_| "CAPACITY")?;
        let s = Self {
            settings,
            start_us,
            deadline_us: start_us.checked_add(PILOT_US).ok_or("CLOCK_RANGE")?,
            samples,
        };
        if s.requested_bytes().is_none_or(|n| n > PILOT_BYTES) {
            return Err("CAPACITY");
        }
        Ok(s)
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn deadline_us(&self) -> UnixMicros {
        self.deadline_us
    }
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }
    pub fn requested_bytes(&self) -> Option<usize> {
        self.settings.requested_allocation_bytes()?.checked_add(
            self.samples.capacity() * std::mem::size_of::<Sample>()
                + std::mem::size_of::<Self>()
                + 2 * 1024 * 1024,
        )
    }
    pub fn disposition(&self) -> &'static str {
        "INCONCLUSIVE"
    }
    pub fn push(&mut self, v: Sample) -> Result<(), &'static str> {
        if v.revision != self.settings.revision() || v.fingerprint != self.settings.fingerprint() {
            return Err("SETTINGS_CHANGED");
        }
        if v.observed_at_us
            < self
                .samples
                .last()
                .map_or(self.start_us, |s| s.observed_at_us)
        {
            return Err("CLOCK_REVERSED");
        }
        if v.observed_at_us > self.deadline_us {
            return Err("PILOT_ENDED");
        }
        if self.samples.len() == MAX_SAMPLES {
            return Err("CAPACITY");
        }
        self.samples.push(v);
        Ok(())
    }
}

/// Operator lifecycle classification only; never a market or predictive calculation.
pub fn source_has_failed(state: &str, reason: &str, events: u64, elapsed_seconds: u64) -> bool {
    (events == 0 && elapsed_seconds >= 30)
        || (events > 0
            && state.eq_ignore_ascii_case("Unavailable")
            && reason != "waiting for public market data"
            && !reason.is_empty())
}
