//! Fixed, opt-in producer evidence. No scheduling or handoff behavior lives here.
//! Tick indices are dimensionless experiment-loop coordinates, not runtime time units.
use super::actual_owner::Probe;
use crate::observation_pipeline::ingress::IngressOutcome;
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tick {
    pub tick_index: u64,
    pub physical_us: u64,
    pub lateness_us: u64,
    pub attempted_before: u64,
    pub owner: Probe,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Failure {
    pub sequence: u64,
    pub handoff_interval_us: (u64, u64),
    pub outcome: IngressOutcome,
    pub owner: Probe,
}
#[derive(Debug, Default)]
pub(crate) struct Arrival {
    pub ticks: u64,
    pub late_ticks: u64,
    pub catchup_run: u64,
    pub longest_catchup: u64,
    pub catchup_start_tick: Option<u64>,
    pub longest_range: Option<(u64, u64)>,
    pub worst_tick: Option<Tick>,
    pub first_failure: Option<Failure>,
    pub outcomes: [u64; 4],
    pub saturated: bool,
}
impl Arrival {
    fn add(value: &mut u64, saturated: &mut bool) {
        if let Some(v) = value.checked_add(1) {
            *value = v;
        } else {
            *saturated = true;
        }
    }
    pub(crate) fn tick(
        &mut self,
        tick_index: u64,
        physical_us: u64,
        lateness_us: u64,
        attempted_before: u64,
        observe: impl FnOnce() -> Probe,
    ) {
        Self::add(&mut self.ticks, &mut self.saturated);
        if lateness_us > 0 {
            Self::add(&mut self.late_ticks, &mut self.saturated);
            Self::add(&mut self.catchup_run, &mut self.saturated);
            self.catchup_start_tick.get_or_insert(tick_index);
            if self.catchup_run > self.longest_catchup {
                self.longest_catchup = self.catchup_run;
                self.longest_range = self.catchup_start_tick.map(|a| (a, tick_index));
            }
        } else {
            self.catchup_run = 0;
            self.catchup_start_tick = None;
        }
        if self.worst_tick.is_none_or(|t| t.lateness_us < lateness_us) {
            self.worst_tick = Some(Tick {
                tick_index,
                physical_us,
                lateness_us,
                attempted_before,
                owner: observe(),
            });
        }
    }
    /// Closed ingress outcomes retain their literal meaning, separate from recorder drops.
    pub(crate) fn outcome(
        &mut self,
        outcome: IngressOutcome,
        sequence: u64,
        handoff_interval_us: (u64, u64),
        observe: impl FnOnce() -> Probe,
    ) {
        let index = match outcome {
            IngressOutcome::Accepted => 0,
            IngressOutcome::Full => 1,
            IngressOutcome::Disconnected => 2,
            IngressOutcome::Unavailable => 3,
        };
        Self::add(&mut self.outcomes[index], &mut self.saturated);
        if outcome != IngressOutcome::Accepted && self.first_failure.is_none() {
            self.first_failure = Some(Failure {
                sequence,
                handoff_interval_us,
                outcome,
                owner: observe(),
            });
        }
    }
}

#[cfg(test)]
mod spec {
    use super::*;
    #[test]
    fn catchup_range_outcomes_and_shared_interval_are_literal_not_independent_maxima() {
        let mut a = Arrival::default();
        let probe = || Probe {
            read_begin_us: 100,
            read_end_us: 103,
            available: true,
            ..Default::default()
        };
        a.tick(0, 10, 0, 0, probe);
        a.tick(1, 110, 3, 20, probe);
        a.tick(2, 210, 10, 40, probe);
        a.tick(3, 300, 0, 60, probe);
        a.tick(4, 440, 40, 80, probe);
        assert_eq!((a.ticks, a.late_ticks, a.longest_catchup), (5, 3, 2));
        assert_eq!(a.longest_range, Some((1, 2)));
        let t = a.worst_tick.unwrap();
        assert_eq!(
            (
                t.tick_index,
                t.physical_us,
                t.lateness_us,
                t.attempted_before
            ),
            (4, 440, 40, 80)
        );
        assert_eq!((t.owner.read_begin_us, t.owner.read_end_us), (100, 103));
        for (i, outcome) in [
            IngressOutcome::Accepted,
            IngressOutcome::Full,
            IngressOutcome::Disconnected,
            IngressOutcome::Unavailable,
            IngressOutcome::Full,
        ]
        .into_iter()
        .enumerate()
        {
            a.outcome(outcome, i as u64, (999, 1000), probe);
        }
        assert_eq!(a.outcomes, [1, 2, 1, 1]);
        let failed = a.first_failure.unwrap();
        assert_eq!(failed.outcome, IngressOutcome::Full);
        assert_eq!(
            (failed.sequence, failed.handoff_interval_us),
            (1, (999, 1000))
        );
        assert!(failed.owner.available);
        assert_eq!(failed.owner.flags, 0);
        assert!(failed.owner.last.is_none() && failed.owner.current.is_none());
        assert!(!a.saturated);
    }
    #[test]
    fn diagnostic_counters_saturate_stickily_and_combined_storage_is_bounded() {
        let mut a = Arrival {
            ticks: u64::MAX,
            catchup_run: u64::MAX,
            outcomes: [u64::MAX; 4],
            ..Default::default()
        };
        a.tick(1, 1, 1, 0, Probe::default);
        a.outcome(IngressOutcome::Accepted, 0, (0, 0), Probe::default);
        assert_eq!(
            (a.ticks, a.catchup_run, a.outcomes[0]),
            (u64::MAX, u64::MAX, u64::MAX)
        );
        assert!(a.saturated);
        a.tick(2, 2, 0, 0, Probe::default);
        assert!(a.saturated);
        assert!(
            super::super::actual_owner::STORAGE_BYTES
                + std::mem::size_of::<Arrival>()
                + std::mem::size_of::<super::super::actual_owner::Snapshot>()
                + std::mem::size_of::<super::super::actual_owner::Span<'static>>()
                <= 4096,
            "combined summaries/readout/active-span copies exceed the diagnostic bound"
        );
    }
}
