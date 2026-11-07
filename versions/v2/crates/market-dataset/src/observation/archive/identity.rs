use std::path::PathBuf;
use v2_market_observation::continuation::{CoveragePrecision, HistoryCoverage};
use v2_runtime_core::SharedSettingsSnapshot;

/// Settings/plan archive identity, DISTINCT from a calculation-owner instance.
/// Nonzero values alone do not prove global namespace uniqueness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArchiveScopeId {
    pub(super) nonce: u64,
    pub(super) epoch: u64,
}
impl ArchiveScopeId {
    /// Validate metadata components; this does not claim a storage namespace.
    pub fn new(runtime_nonce: u64, scope_epoch: u64) -> Result<Self, String> {
        if runtime_nonce == 0 || scope_epoch == 0 {
            return Err("zero archive scope component".into());
        }
        Ok(Self {
            nonce: runtime_nonce,
            epoch: scope_epoch,
        })
    }
    /// Caller-supplied runtime component; distinct from an owner's process ID.
    #[must_use]
    pub const fn runtime_nonce(self) -> u64 {
        self.nonce
    }
    /// Non-reused scope allocation epoch supplied by the future registry.
    #[must_use]
    pub const fn scope_epoch(self) -> u64 {
        self.epoch
    }
}

/// Expected dependency value. Construction is NOT proof that commit occurred;
/// obtain it from a durable ACK or a separately validated capture dependency.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArchivePrefixReference {
    pub(super) scope: ArchiveScopeId,
    pub(super) cohort: u64,
    pub(super) digest: [u8; 32],
}
impl ArchivePrefixReference {
    /// Construct an expected value, not evidence that storage commit occurred.
    pub fn new(
        scope: ArchiveScopeId,
        cohort: u64,
        manifest_sha256: [u8; 32],
    ) -> Result<Self, String> {
        if cohort == 0 {
            return Err("zero archive cohort".into());
        }
        Ok(Self {
            scope,
            cohort,
            digest: manifest_sha256,
        })
    }
    /// Original archive scope, never inferred from the latest active plan.
    #[must_use]
    pub const fn scope(self) -> ArchiveScopeId {
        self.scope
    }
    /// Closed-cohort identity; each successor references exactly the prior one.
    #[must_use]
    pub const fn cohort(self) -> u64 {
        self.cohort
    }
    /// Expected immutable manifest digest, not a hash inferred by discovery.
    #[must_use]
    pub const fn manifest_sha256(self) -> [u8; 32] {
        self.digest
    }
}

/// Finalized actor-supplied cohort counters. Actual gate quiescence must be
/// established by the future admission owner, not by constructing this value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArchiveCohortSummary {
    pub attempted_records: u64,
    pub accepted_details: u64,
    pub unavailable_details: u64,
    pub attempt_precision: CoveragePrecision,
    pub omissions: HistoryCoverage,
    pub closed_at_us: u64,
}
impl ArchiveCohortSummary {
    pub(super) fn validate(self) -> Result<(), String> {
        let sum = self.accepted_details.checked_add(self.unavailable_details);
        if self.closed_at_us == 0
            || sum.unwrap_or(u64::MAX) != self.attempted_records
            || sum.is_none() && self.attempt_precision == CoveragePrecision::Exact
        {
            return Err("inconsistent archive counter partition".into());
        }
        Ok(())
    }
    pub(super) fn following(self, previous: Option<Self>) -> Result<Self, String> {
        self.validate()?;
        let Some(previous) = previous else {
            return Ok(self);
        };
        if self.closed_at_us < previous.closed_at_us {
            return Err("archive availability time regressed".into());
        }
        let mut precision = if self.attempt_precision == CoveragePrecision::LowerBound
            || previous.attempt_precision == CoveragePrecision::LowerBound
        {
            CoveragePrecision::LowerBound
        } else {
            CoveragePrecision::Exact
        };
        let mut add = |a: u64, b: u64| match a.checked_add(b) {
            Some(sum) => sum,
            None => {
                precision = CoveragePrecision::LowerBound;
                u64::MAX
            }
        };
        let attempted_records = add(previous.attempted_records, self.attempted_records);
        let accepted_details = add(previous.accepted_details, self.accepted_details);
        let unavailable_details = add(previous.unavailable_details, self.unavailable_details);
        let mut omissions = previous.omissions;
        omissions.record_omission(
            self.omissions.omitted_rows(),
            self.omissions.omitted_transitions(),
        );
        if self.omissions.precision() == CoveragePrecision::LowerBound {
            omissions.mark_non_exact();
        }
        let result = Self {
            attempted_records,
            accepted_details,
            unavailable_details,
            attempt_precision: precision,
            omissions,
            closed_at_us: self.closed_at_us,
        };
        result.validate()?;
        Ok(result)
    }
}

/// Opaque validated storage result; contains the full supplied Settings handle.
/// It proves storage verification, not source truth or publisher quiescence.
#[derive(Clone)]
pub struct ArchivePrefixAck {
    pub(super) anchor: PathBuf,
    pub(super) reference: ArchivePrefixReference,
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) cohort_summary: ArchiveCohortSummary,
    pub(super) cumulative: ArchiveCohortSummary,
}
impl ArchivePrefixAck {
    /// Dependency value eligible for a later separately committed capture.
    #[must_use]
    pub const fn reference(&self) -> ArchivePrefixReference {
        self.reference
    }
    /// SAME full immutable Settings allocation supplied to the storage owner.
    #[must_use]
    pub fn settings_snapshot(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    /// This cohort's counts; accepted details equal actually consumed details.
    #[must_use]
    pub const fn cohort_summary(&self) -> ArchiveCohortSummary {
        self.cohort_summary
    }
    /// Scope totals from disjoint cohorts, preserving all prior uncertainty.
    #[must_use]
    pub const fn cumulative_summary(&self) -> ArchiveCohortSummary {
        self.cumulative
    }
}
