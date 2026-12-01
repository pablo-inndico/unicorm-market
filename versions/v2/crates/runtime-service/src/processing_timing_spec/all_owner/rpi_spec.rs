//! Independent RPI item interval uses its own original Instant admission clock.
use super::{CONTEXT, Recorder, cpu_wall::Start, matches, owner, state};
use crate::observation_pipeline::rpi_depth_mapper::RpiDepthWorkItem;
use std::time::Instant;
use v2_market_observation::ObservationFamily as F;
pub(crate) struct RpiGuard {
    r: &'static Recorder,
    start: Instant,
    paired_start: Option<Start>,
}
pub(crate) fn rpi_begin(item: &RpiDepthWorkItem) -> Option<RpiGuard> {
    let r = CONTEXT.get()?;
    owner(r, true, |o| {
        if !matches(r, &item.settings) {
            o.flags |= 1;
        }
        let row = &mut o.rows[state::index(F::RpiDepth)][0];
        row.begun += 1;
        if !row
            .queue
            .record(item.admitted_at.elapsed().as_micros() as u64)
        {
            o.flags |= 4;
        }
    });
    Some(RpiGuard {
        r,
        start: Instant::now(),
        paired_start: Some(Start::now()),
    })
}
impl Drop for RpiGuard {
    fn drop(&mut self) {
        let elapsed = self.start.elapsed().as_micros() as u64;
        let paired = self.paired_start.take().map(Start::finish);
        owner(self.r, true, |o| {
            let row = &mut o.rows[state::index(F::RpiDepth)][0];
            if !row.body.record(elapsed) {
                o.flags |= 4;
            }
            row.ended += 1;
            if std::thread::panicking() {
                row.interrupted += 1;
                o.flags |= 64;
            } else {
                if let Some(paired) = paired {
                    row.paired.record(row.begun, elapsed, false, paired);
                } else {
                    o.flags |= 16384;
                }
                row.completed += 1;
                row.burst += u64::from(state::burst(self.r.epoch.get()));
            }
        });
    }
}
