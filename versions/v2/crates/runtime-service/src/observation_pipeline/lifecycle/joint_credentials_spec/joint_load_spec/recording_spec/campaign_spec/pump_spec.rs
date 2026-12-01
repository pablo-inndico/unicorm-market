//! Canonical producer never waits for a secondary consumer to drain.
use super::super::super::super::Profile;
use super::{Fixture, STACK_BYTES, sources, wait};
use crate::observation_pipeline::linked_recorder::blocked_spec::Control;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use v2_market_dataset::ObservationRecorderStatus;
use v2_market_observation::ObservationFamily as F;

#[derive(Default)]
pub(super) struct Counts {
    pub trades: u64,
    pub references: u64,
    pub liquidations: u64,
    pub depth: u64,
    pub samples: u64,
    pub rpi: u64,
    pub late_ticks: u64,
    pub sampled_late_ticks: u64,
    pub rpi_late_ticks: u64,
    pub prebinding_not_ready: u64,
    pub burst_duration_us: u64,
    pub burst_start: Vec<ObservationRecorderStatus>,
    pub burst_end: Vec<ObservationRecorderStatus>,
}
impl Counts {
    pub fn canonical(&self) -> u64 {
        8 + self.trades + self.references + self.liquidations + self.depth + self.samples
    }
    pub fn expected(&self) -> [u64; 12] {
        std::array::from_fn(|i| match F::ALL[i] {
            F::ExecutedTrade => self.trades + 1,
            F::ReferencePrice => self.references + 1,
            F::ForcedLiquidation => self.liquidations + 1,
            F::CurrentOpenInterest => self.samples + 1,
            F::HistoricalOpenInterest => self.samples,
            F::RpiDepth => self.rpi + 2,
            F::DerivedMetric => 0,
            _ => self.samples + 1,
        })
    }
}
struct Cancel<'a>(&'a AtomicBool);
struct CancelOnPanic<'a>(&'a AtomicBool);
impl Drop for CancelOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.store(true, Ordering::Release);
        }
    }
}
impl Drop for Cancel<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}
pub(super) fn run(f: &Fixture, gate: &mut Control, profile: &Profile, epoch: Instant) -> Counts {
    let cancel = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let _cancel = Cancel(&cancel);
        let rpi = std::thread::Builder::new()
            .name("joint-rpi-producer".into())
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, || {
                let _guard = CancelOnPanic(&cancel);
                sources::rpi(f, epoch, &cancel)
            })
            .unwrap();
        let sampled = std::thread::Builder::new()
            .name("joint-sampled-producer".into())
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, || {
                let _guard = CancelOnPanic(&cancel);
                sources::sampled(f, epoch, &cancel)
            })
            .unwrap();
        let mut c = Counts::default();
        let mut burst_started = None;
        let mut supervision_gap = 0u128;
        let mut last_supervision = Instant::now();
        for tick in 0..60_000 {
            let deadline = epoch + Duration::from_millis(tick);
            assert!(wait(deadline, &cancel));
            c.late_ticks += u64::from(deadline.elapsed() >= Duration::from_millis(1));
            if tick % 1000 == 0 {
                let (live, peak, _, _) = profile.statistics();
                let base = f.kernel.evidence.status().recorder;
                println!(
                    "JOINT_MEMORY_SAMPLE tick={tick} live={live} cumulative_peak={peak} extra_producer_stacks={} base_queue={:?} base_records={} base_incomplete={} base_error={:?}",
                    2 * STACK_BYTES,
                    base.queue,
                    base.records,
                    base.incomplete_segments,
                    base.last_error
                );
            }
            if tick == 10_000 {
                let rows = gate.live_status();
                let blocked = &rows[usize::from(F::ExecutedTrade.code() - 1)];
                println!("JOINT_BLOCKED {blocked:?}");
                assert_eq!(blocked.records, 0, "native gate failed to hold recorder");
                assert!(blocked.depth > 0 && blocked.drops > 0);
                assert!(
                    rows.iter()
                        .any(|r| r.family == F::GlobalAccountRatio && r.market_records > 0)
                );
                let (_, peak, _, _) = profile.statistics();
                assert!(
                    peak + 2 * STACK_BYTES < 96 * 1024 * 1024,
                    "blocked peak={} plus producer_stacks={}",
                    peak,
                    2 * STACK_BYTES
                );
                gate.release();
            }
            if tick == 30_000 {
                burst_started = Some(Instant::now());
                c.burst_start = gate.live_status();
            }
            if tick == 35_000 {
                c.burst_end = gate.live_status();
                c.burst_duration_us = burst_started.unwrap().elapsed().as_micros() as u64;
            }
            let multiplier = if (30_000..35_000).contains(&tick) {
                2
            } else {
                1
            };
            for _ in 0..20 * multiplier {
                c.trades += 1;
                accept(f, 0, c.trades + 1);
            }
            if tick % 5 == 0 {
                for _ in 0..multiplier {
                    accept(f, 1, 0);
                    c.references += 1;
                    accept(f, 2, 0);
                    c.liquidations += 1;
                }
            }
            if tick % 100 == 0 {
                c.depth += 1;
                let event = super::inputs::delta(crate::now_us(), 102 + c.depth);
                assert!(
                    crate::workers_market::accept_polled_event(
                        &f.kernel.state,
                        &f.kernel.projection,
                        &f.kernel.evidence,
                        Some(event),
                        None,
                        &f.pipeline
                    )
                    .is_none()
                );
            }
            f.kernel
                .state
                .lock()
                .unwrap()
                .runtime
                .supervise_open_positions_at(crate::now_us());
            supervision_gap = supervision_gap.max(last_supervision.elapsed().as_micros());
            last_supervision = Instant::now();
        }
        assert!(wait(epoch + Duration::from_secs(60), &cancel));
        (c.rpi, c.rpi_late_ticks) = rpi.join().unwrap();
        (c.samples, c.sampled_late_ticks, c.prebinding_not_ready) = sampled.join().unwrap();
        println!(
            "JOINT_ARRIVALS trades={} reference={} liquidation={} samples={} rpi={} depth={} elapsed_us={} late_1ms={} late_rpi_1ms={} late_sampled_50ms={} prebinding_not_ready={} supervision_max_gap_us={supervision_gap}",
            c.trades,
            c.references,
            c.liquidations,
            c.samples,
            c.rpi,
            c.depth,
            epoch.elapsed().as_micros(),
            c.late_ticks,
            c.rpi_late_ticks,
            c.sampled_late_ticks,
            c.prebinding_not_ready
        );
        assert_eq!(
            (
                c.trades,
                c.references,
                c.liquidations,
                c.samples,
                c.rpi,
                c.depth
            ),
            (1_300_000, 13_000, 13_000, 650, 65_000, 600)
        );
        c
    })
}
fn accept(f: &Fixture, kind: usize, sequence: u64) {
    let event = super::super::super::drive::market_input(
        kind,
        &f.kernel.settings,
        crate::now_us(),
        sequence,
    );
    assert!(
        crate::workers_market::accept_polled_futures_event(
            &f.kernel.state,
            &f.kernel.projection,
            &f.kernel.evidence,
            Some(event),
            &f.pipeline
        )
        .is_none()
    );
}
