//! Measure actual mapper/admission; reuse the sole existing allocator's local TLS.
use super::super::super::{LOCAL_HANDOFF_ALLOCATION_CALLS, MEASURE_HANDOFF_ALLOCATIONS};
use super::super::actual_owner::cpu_now;
use super::{CONTEXT, Recorder, matches, state};
use std::{cell::Cell, sync::atomic::Ordering, time::Instant};
use v2_market_observation::ObservationFamily as F;
use v2_runtime_core::{MarketEvent, SharedSettingsSnapshot};
pub(crate) struct HandoffGuard {
    r: &'static Recorder,
    family: F,
    start: Instant,
    cpu: Option<u64>,
    before: usize,
    prior: bool,
}
pub(crate) fn handoff(event: &MarketEvent, s: &SharedSettingsSnapshot) -> Option<HandoffGuard> {
    let r = CONTEXT.get()?;
    let family = match event {
        MarketEvent::Trade(_) | MarketEvent::AggressorTrade(_) => F::ExecutedTrade,
        MarketEvent::MarkPrice(_)
        | MarketEvent::ReferencePrice(_)
        | MarketEvent::SpotTrade(_)
        | MarketEvent::SpotBook(_) => F::ReferencePrice,
        MarketEvent::OpenInterest(_) => F::CurrentOpenInterest,
        MarketEvent::Liquidation(_) => F::ForcedLiquidation,
        _ => return None,
    };
    if !matches(r, s) {
        r.busy.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let prior = MEASURE_HANDOFF_ALLOCATIONS.with(|v| v.replace(true));
    let before = LOCAL_HANDOFF_ALLOCATION_CALLS.with(Cell::get);
    let cpu = cpu_now();
    Some(HandoffGuard {
        r,
        family,
        start: Instant::now(),
        cpu,
        before,
        prior,
    })
}
impl Drop for HandoffGuard {
    fn drop(&mut self) {
        let wall = self.start.elapsed().as_micros() as u64;
        let cpu = cpu_now()
            .zip(self.cpu)
            .and_then(|(end, start)| end.checked_sub(start));
        let calls = LOCAL_HANDOFF_ALLOCATION_CALLS.with(Cell::get) - self.before;
        MEASURE_HANDOFF_ALLOCATIONS.with(|v| v.set(self.prior));
        match self.r.handoffs.rows[state::index(self.family)].try_lock() {
            Ok(mut row) => {
                row.calls += 1;
                row.allocations += calls as u64;
                if !row.wall.record(wall) {
                    self.r.handoffs.flags.fetch_or(4, Ordering::Relaxed);
                }
                if let Some(cpu) = cpu {
                    if !row.cpu.record(cpu) {
                        self.r.handoffs.flags.fetch_or(4, Ordering::Relaxed);
                    }
                } else {
                    row.missing_cpu += 1;
                }
                if std::thread::panicking() {
                    row.interrupted += 1;
                }
            }
            Err(_) => {
                self.r.busy.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}
