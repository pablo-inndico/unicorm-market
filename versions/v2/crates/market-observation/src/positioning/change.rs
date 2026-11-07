//! Bounded descriptive series; numerical readiness is not source authority.
use super::{GLOBAL_ACCOUNT_PERIOD_US as P, snapshot::GlobalAccountFact};
use crate::{FormulaId, MetricId, MetricIdentity};
use v2_runtime_core::{MeasurementUnit, Ratio, SharedSettingsSnapshot};

/// Disposition of one causal provider response, separate from metric readiness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SeriesDisposition {
    Rejected,
    First,
    Advanced,
    Gap,
    Confirmed,
    RevisedCurrent,
    RevisedPrevious,
    IgnoredOlder,
    Exhausted,
}
/// Why the pure series can or cannot supply a numerical change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangeReason {
    Ready,
    MissingPredecessor,
    Gap,
    ZeroPredecessor,
    ArithmeticOverflow,
    Stale,
    ClockRegression,
    Exhausted,
}
/// One retained provider period and its checked market-tuple revision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevisedGlobalAccountFact {
    pub fact: GlobalAccountFact,
    pub revision: u64,
}
/// Immutable descriptive result. Operational quality must additionally qualify it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlobalAccountChangeSnapshot {
    pub schema_version: u16,
    pub identity: MetricIdentity,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub source_generation: u64,
    pub assessed_at_us: u64,
    pub previous: Option<RevisedGlobalAccountFact>,
    pub current: Option<RevisedGlobalAccountFact>,
    pub distinct_periods: u64,
    pub reason: ChangeReason,
    pub value: Option<Ratio>,
}
/// Two periods and one cached arithmetic result; no I/O, queue or market archive.
pub struct GlobalAccountSeries {
    settings: SharedSettingsSnapshot,
    generation: u64,
    request: u64,
    last_admission: u64,
    previous: Option<RevisedGlobalAccountFact>,
    current: Option<RevisedGlobalAccountFact>,
    periods: u64,
    exhausted: bool,
    reason: ChangeReason,
    value: Option<Ratio>,
}
impl GlobalAccountSeries {
    /// Retain the same full immutable applied allocation supplied by the caller.
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            settings,
            generation: 0,
            request: 0,
            last_admission: 0,
            previous: None,
            current: None,
            periods: 0,
            exhausted: false,
            reason: ChangeReason::MissingPredecessor,
            value: None,
        }
    }
    /// Original complete internal Settings authority, never a reduced DTO.
    pub fn settings_snapshot(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    /// Consume a normalized fact at its causal runtime admission time.
    pub fn apply(
        &mut self,
        fact: GlobalAccountFact,
        settings: &SharedSettingsSnapshot,
        admitted_at_us: u64,
    ) -> SeriesDisposition {
        use SeriesDisposition as D;
        let source = fact.header.sample.source;
        if !std::sync::Arc::ptr_eq(settings, &self.settings)
            || self.settings.schema_version() < 9
            || !self
                .settings
                .candidate()
                .observation_policy
                .global_account_ratio_sampler
            || !fact.details.matches_header(&fact.header)
            || source.settings_revision != self.settings.revision()
            || source.settings_fingerprint != self.settings.fingerprint()
            || source.pair.as_str() != self.settings.candidate().pair().as_str()
            || source.source_generation < self.generation
            || admitted_at_us < fact.header.sample.receive_time_us
            || admitted_at_us < self.last_admission
            || source.source_generation == self.generation
                && fact.details.request_sequence <= self.request
        {
            return D::Rejected;
        }
        if source.source_generation > self.generation {
            *self = Self::new(self.settings.clone());
            self.generation = source.source_generation;
        }
        if self.exhausted {
            return D::Exhausted;
        }
        let end = fact.details.period_end_us;
        let disposition = match self.current {
            None => {
                let Some(count) = self.periods.checked_add(1) else {
                    return self.exhaust();
                };
                self.current = Some(RevisedGlobalAccountFact { fact, revision: 1 });
                self.periods = count;
                D::First
            }
            Some(current) if end > current.fact.details.period_end_us => {
                let Some(count) = self.periods.checked_add(1) else {
                    return self.exhaust();
                };
                let consecutive = end - current.fact.details.period_end_us == P;
                self.previous = consecutive.then_some(current);
                self.current = Some(RevisedGlobalAccountFact { fact, revision: 1 });
                self.periods = count;
                self.reason = if consecutive {
                    ChangeReason::Ready
                } else {
                    ChangeReason::Gap
                };
                if consecutive { D::Advanced } else { D::Gap }
            }
            Some(current) if end == current.fact.details.period_end_us => {
                let changed = !same_tuple(fact, current.fact);
                let revision = if changed {
                    let Some(n) = current.revision.checked_add(1) else {
                        return self.exhaust();
                    };
                    n
                } else {
                    current.revision
                };
                self.current = Some(RevisedGlobalAccountFact { fact, revision });
                if changed {
                    D::RevisedCurrent
                } else {
                    D::Confirmed
                }
            }
            _ => {
                if let Some(previous) = self.previous
                    && end == previous.fact.details.period_end_us
                {
                    let changed = !same_tuple(fact, previous.fact);
                    let revision = if changed {
                        let Some(n) = previous.revision.checked_add(1) else {
                            return self.exhaust();
                        };
                        n
                    } else {
                        previous.revision
                    };
                    self.previous = Some(RevisedGlobalAccountFact { fact, revision });
                    if changed {
                        D::RevisedPrevious
                    } else {
                        D::Confirmed
                    }
                } else {
                    D::IgnoredOlder
                }
            }
        };
        self.request = fact.details.request_sequence;
        self.last_admission = admitted_at_us;
        if !matches!(disposition, D::Confirmed | D::IgnoredOlder) {
            self.recalculate();
        }
        disposition
    }
    /// Read cached arithmetic and evaluate temporal qualification only.
    pub fn snapshot(&self, now_us: u64) -> GlobalAccountChangeSnapshot {
        let max_age = self
            .settings
            .candidate()
            .observation_policy
            .global_account_ratio_stale_after_us;
        let mut reason = self.reason;
        for period in [self.previous, self.current].into_iter().flatten() {
            match now_us.checked_sub(period.fact.details.period_end_us) {
                None => reason = ChangeReason::ClockRegression,
                Some(age) if age > max_age => reason = ChangeReason::Stale,
                _ => {}
            }
        }
        if now_us < self.last_admission {
            reason = ChangeReason::ClockRegression;
        }
        if self.exhausted {
            reason = ChangeReason::Exhausted;
        }
        GlobalAccountChangeSnapshot {
            schema_version: 1,
            identity: MetricIdentity::new(
                MetricId::GlobalAccountRatioChange,
                FormulaId::RatioChangeV1,
                MeasurementUnit::Ratio,
                P,
            )
            .unwrap(),
            settings_revision: self.settings.revision(),
            settings_fingerprint: self.settings.fingerprint(),
            source_generation: self.generation,
            assessed_at_us: now_us,
            previous: self.previous,
            current: self.current,
            distinct_periods: self.periods,
            reason,
            value: (reason == ChangeReason::Ready)
                .then_some(self.value)
                .flatten(),
        }
    }
    fn exhaust(&mut self) -> SeriesDisposition {
        self.exhausted = true;
        self.value = None;
        self.reason = ChangeReason::Exhausted;
        SeriesDisposition::Exhausted
    }
    fn recalculate(&mut self) {
        self.value = None;
        let (Some(previous), Some(current)) = (self.previous, self.current) else {
            if self.reason != ChangeReason::Gap {
                self.reason = ChangeReason::MissingPredecessor;
            }
            return;
        };
        let previous = previous.fact.details.long_short_ratio;
        if previous == 0.0 {
            self.reason = ChangeReason::ZeroPredecessor;
            return;
        }
        let value = (current.fact.details.long_short_ratio - previous) / previous;
        if value.is_finite() && value >= -1.0 {
            self.value = Some(value);
            self.reason = ChangeReason::Ready;
        } else {
            self.reason = ChangeReason::ArithmeticOverflow;
        }
    }
}
fn same_tuple(a: GlobalAccountFact, b: GlobalAccountFact) -> bool {
    let a = a.details;
    let b = b.details;
    [
        a.long_short_ratio.to_bits(),
        a.long_account_fraction.to_bits(),
        a.short_account_fraction.to_bits(),
    ] == [
        b.long_short_ratio.to_bits(),
        b.long_account_fraction.to_bits(),
        b.short_account_fraction.to_bits(),
    ]
}
#[cfg(test)]
#[path = "change_adversarial_spec.rs"]
mod adversarial_spec;
#[cfg(test)]
#[path = "change_spec.rs"]
mod spec;
