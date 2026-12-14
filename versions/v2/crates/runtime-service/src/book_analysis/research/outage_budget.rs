//! Bounded censoring of source outages in a long live study.
//!
//! A study used to end the first time a fresh valid source or an accepted
//! native reference was missing for more than 30 s, so one transient gap ended
//! a 112 h campaign. Calendar inference already keeps every fragment with its
//! real time gap (`has_irreversible_dependence_gap` is false for v3), so a gap
//! only has to be excluded, not fatal. User decision 2026-12-08: a gap longer
//! than the 30 s watchdog is a censored episode, and the study ends only when
//! one episode exceeds 15 min or all episodes together exceed 2 h.
use serde_json::{Value, json};

/// Silence after which a gap becomes a censored outage episode.
pub(super) const OUTAGE_AFTER_US: u64 = super::sampled_worker::NATIVE_WATCHDOG_US;
/// Longest single outage the study tolerates.
pub(super) const EPISODE_LIMIT_US: u64 = 15 * 60 * 1_000_000;
/// Longest total censored time the study tolerates.
pub(super) const TOTAL_LIMIT_US: u64 = 2 * 3_600 * 1_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum OutageVerdict {
    /// Inputs are current; nothing to censor.
    Healthy,
    /// An episode starts: the study censors its pending endpoints once.
    Opened,
    /// The episode continues inside its bounds: the study keeps running.
    Censored,
    /// A bound was exceeded: the study ends with this outcome.
    Terminal(&'static str),
}

#[derive(Debug, Default)]
pub(super) struct OutageBudget {
    open_since: Option<u64>,
    assessed_at: u64,
    closed_us: u64,
    episodes: u64,
    longest_us: u64,
}

impl OutageBudget {
    /// `last_good` is the older of the last fresh valid source and the last
    /// accepted native reference.
    pub(super) fn assess(&mut self, now: u64, last_good: u64) -> OutageVerdict {
        self.assessed_at = now;
        if now.saturating_sub(last_good) <= OUTAGE_AFTER_US {
            if let Some(from) = self.open_since.take() {
                let length = last_good.saturating_sub(from);
                self.closed_us = self.closed_us.saturating_add(length);
                self.longest_us = self.longest_us.max(length);
            }
            return OutageVerdict::Healthy;
        }
        let opened = self.open_since.is_none();
        if opened {
            self.episodes += 1;
        }
        let from = *self.open_since.get_or_insert(last_good);
        let current = now.saturating_sub(from);
        if current > EPISODE_LIMIT_US {
            OutageVerdict::Terminal("SOURCE_OUTAGE_15M")
        } else if self.closed_us.saturating_add(current) > TOTAL_LIMIT_US {
            OutageVerdict::Terminal("CUMULATIVE_OUTAGE_2H")
        } else if opened {
            OutageVerdict::Opened
        } else {
            OutageVerdict::Censored
        }
    }

    /// Receipt for status and failure diagnostics, as of the last assessment.
    pub(super) fn to_json(&self) -> Value {
        let current = self
            .open_since
            .map_or(0, |from| self.assessed_at.saturating_sub(from));
        json!({"policy":"censored-outage-v1","outage_after_us":OUTAGE_AFTER_US,
            "episode_limit_us":EPISODE_LIMIT_US,"total_limit_us":TOTAL_LIMIT_US,
            "episodes":self.episodes,"censored_us":self.closed_us.saturating_add(current),
            "longest_us":self.longest_us.max(current),"open_us":current})
    }
}

impl super::sampled_driver::SampledStudyDriver {
    /// Applies the outage bounds to this turn. `healthy` is the last time the
    /// source was fresh and valid; the native reference clock is the driver's.
    /// `now` is the loop's clock and may be older than the study's own clock.
    pub(super) fn assess_outage(&mut self, now: u64, healthy: u64) -> Result<(), String> {
        let last_good = self.native_at.map_or(healthy, |at| at.min(healthy));
        match self.outages.assess(now, last_good) {
            OutageVerdict::Healthy | OutageVerdict::Censored => Ok(()),
            OutageVerdict::Opened => {
                // This turn's `poll` read a later clock than the loop's `now` and
                // may have advanced the study there; never suspend before it.
                let clock = self.study.as_ref().and_then(|s| s.clock());
                self.suspend(
                    clock.map_or(now, |at| at.max(now)),
                    v2_analysis_contracts::InputReason::MissingInput,
                )
                .map_err(|r| format!("SAMPLED_NATIVE_{r:?}"))
            }
            OutageVerdict::Terminal(why) => Err(why.to_owned()),
        }
    }
}

#[cfg(test)]
#[path = "outage_budget_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "outage_driver_spec.rs"]
mod driver_spec;
