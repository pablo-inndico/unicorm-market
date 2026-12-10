//! Bounded Entry Risk lane state: one pending slot, one running, one result.
//!
//! Pure state with no thread, lock, clock or I/O: `runtime-service` owns the
//! worker that drives it. A newer candidate replaces the pending one; ingest
//! is never slowed. A late or panicking assessment blocks that entry only.
use std::panic::{AssertUnwindSafe, catch_unwind};
use v2_risk_contracts::{EntryAssessment, VerdictUnavailable};
use v2_runtime_core::{DurationMicros, UnixMicros};

/// Bounded counters of the lane.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LaneMetrics {
    pub submitted: u64,
    pub coalesced: u64,
    pub completed: u64,
    pub deadline_misses: u64,
    pub faults: u64,
}

/// What one run of the lane produced.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "fixed-size Copy rule table; boxing would allocate on the risk path"
)]
pub enum LaneOutcome {
    Assessed {
        assessment: EntryAssessment,
        latency_us: DurationMicros,
    },
    Unavailable {
        reason: VerdictUnavailable,
        latency_us: DurationMicros,
    },
}

/// One pending candidate, at most one running, the latest result.
#[derive(Debug)]
pub struct RiskLane<J> {
    pending: Option<J>,
    running: bool,
    result: Option<LaneOutcome>,
    deadline_us: DurationMicros,
    metrics: LaneMetrics,
}

impl<J> RiskLane<J> {
    pub fn new(deadline_us: DurationMicros) -> Self {
        Self {
            pending: None,
            running: false,
            result: None,
            deadline_us,
            metrics: LaneMetrics::default(),
        }
    }
    /// Offers a candidate. Never blocks; replaces a pending older candidate.
    pub fn submit(&mut self, candidate: J) {
        self.metrics.submitted += 1;
        if self.pending.replace(candidate).is_some() {
            self.metrics.coalesced += 1;
        }
    }
    /// Runs the pending candidate, if any and if nothing is running.
    /// `clock` is read once before and once after the work. A panic in a rule
    /// is contained here and reported as an unavailable outcome.
    pub fn run_pending(
        &mut self,
        mut clock: impl FnMut() -> UnixMicros,
        work: impl FnOnce(&J) -> EntryAssessment,
    ) -> Option<LaneOutcome> {
        if self.running {
            return None;
        }
        let candidate = self.pending.take()?;
        self.running = true;
        let started_us = clock();
        let result = catch_unwind(AssertUnwindSafe(|| work(&candidate)));
        let latency_us = clock().saturating_sub(started_us);
        self.running = false;
        self.metrics.completed += 1;
        let unavailable = |reason| LaneOutcome::Unavailable { reason, latency_us };
        let outcome = match result {
            Err(_) => {
                self.metrics.faults += 1;
                unavailable(VerdictUnavailable::RuleFault)
            }
            // A late assessment is discarded: it must never be published.
            Ok(_) if latency_us > self.deadline_us => {
                self.metrics.deadline_misses += 1;
                unavailable(VerdictUnavailable::DeadlineMissed)
            }
            Ok(assessment) => LaneOutcome::Assessed {
                assessment,
                latency_us,
            },
        };
        self.result = Some(outcome);
        Some(outcome)
    }
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn is_running(&self) -> bool {
        self.running
    }
    pub fn latest(&self) -> Option<LaneOutcome> {
        self.result
    }
    pub fn metrics(&self) -> LaneMetrics {
        self.metrics
    }
}
