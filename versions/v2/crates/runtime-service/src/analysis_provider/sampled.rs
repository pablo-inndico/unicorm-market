//! Bounded metadata witness for native cadence returns, never a second calculator.
use super::*;
use std::collections::VecDeque;
#[derive(Clone, Copy)]
struct Point {
    index: u64,
    observed: u64,
    predecessor: Option<u64>,
    known: bool,
}
pub(super) struct SampledLedger {
    points: VecDeque<Point>,
    last: Option<(u64, u64, u64, u64, u64)>,
    last_valid: Option<u64>,
    epoch: u64,
    raw_transitions: u64,
    raw_gaps: u64,
    unknown: u64,
    missing: u64,
}
impl Default for SampledLedger {
    fn default() -> Self {
        Self {
            points: VecDeque::new(),
            last: None,
            last_valid: None,
            epoch: 1,
            raw_transitions: 0,
            raw_gaps: 0,
            unknown: 0,
            missing: 0,
        }
    }
}
impl SampledLedger {
    pub fn observe(
        &mut self,
        s: &SharedSettingsSnapshot,
        c: Arc<ContextSnapshot>,
        m: &MarketStateSnapshot,
    ) -> Option<Arc<SampledContextProof>> {
        let index = c.last_sample_index?;
        if self.last.is_some_and(|p| p.0 == index) {
            return None;
        }
        let required = c
            .policy
            .slow_window_us
            .div_ceil(c.cadence_us.max(1))
            .saturating_add(3) as usize;
        if required > 4096 {
            return None;
        }
        if self.points.capacity() == 0 {
            self.points = VecDeque::with_capacity(required);
        }
        let mut known = c.observed_samples == 1;
        if let Some((previous, observed, _missing, raw, gaps)) = self.last {
            if index < previous || c.observed_samples < observed {
                self.points.clear();
                self.last_valid = None;
                self.epoch = self.epoch.checked_add(1).unwrap_or(0);
            } else {
                known = self.last_valid.is_some() && c.observed_samples == observed + 1;
                if c.observed_samples > observed + 1 {
                    self.missing = self
                        .missing
                        .saturating_add(c.observed_samples - observed - 1);
                }
                // Known invalid slots retain history; unknown contributions still revoke scope.
                if index != previous + 1 || c.observed_samples > observed + 1 {
                    self.epoch = self.epoch.checked_add(1).unwrap_or(0);
                }
            }
            if raw != m.source_generation {
                self.raw_transitions = self.raw_transitions.saturating_add(1);
                self.unknown = self.unknown.saturating_add(1);
            }
            self.raw_gaps = self
                .raw_gaps
                .saturating_add(m.gap_count.saturating_sub(gaps));
        }
        let contributed = c.fast.valid_book
            && m.validity == BookValidity::Valid
            && self.last.is_none_or(|p| c.observed_samples > p.1);
        if contributed {
            // One metadata entry per actually observed native contribution; never fill missing slots.
            if self.points.len() == self.points.capacity() {
                self.points.pop_front();
            }
            self.points.push_back(Point {
                index,
                observed: c.observed_samples,
                predecessor: if known { self.last_valid } else { None },
                known,
            });
            self.last_valid = Some(index);
        }
        self.last = Some((
            index,
            c.observed_samples,
            c.missing_samples,
            m.source_generation,
            m.gap_count,
        ));
        let cutoff = index.saturating_sub(c.policy.slow_window_us / c.cadence_us.max(1));
        while self.points.len() > 1 && self.points.get(1).is_some_and(|p| p.index < cutoff) {
            self.points.pop_front();
        }
        Some(Arc::new(SampledContextProof {
            settings: s.clone(),
            context: c.clone(),
            series_epoch: self.epoch,
            fast: self.window(&c.fast, index, c.cadence_us),
            slow: self.window(&c.slow, index, c.cadence_us),
            raw_transitions: self.raw_transitions,
            raw_gaps: self.raw_gaps,
            unknown_transitions: self.unknown,
            missing_publications: self.missing,
        }))
    }
    fn window(&self, f: &ContextFeatures, index: u64, cadence: u64) -> SampledWindowProof {
        let cutoff = index.saturating_sub(f.window_us / cadence.max(1));
        let mut first = None;
        let mut last = None;
        let mut count = 0;
        let mut all = true;
        let mut observed = None;
        for p in self.points.iter().filter(|p| p.index >= cutoff) {
            first = first.or(Some(*p));
            last = Some(*p);
            count += 1;
            all &= p.known && observed.is_none_or(|o| p.observed == o + 1);
            observed = Some(p.observed);
        }
        SampledWindowProof {
            window_us: f.window_us,
            first_index: first.map(|p| p.index),
            last_index: last.map(|p| p.index),
            observations: count,
            predecessor_index: first.and_then(|p| p.predecessor),
            predecessor_known: first.is_some_and(|p| p.known),
            contributions_observed: all
                && count == f.observations
                && last.is_some_and(|p| p.index == index),
        }
    }
}
