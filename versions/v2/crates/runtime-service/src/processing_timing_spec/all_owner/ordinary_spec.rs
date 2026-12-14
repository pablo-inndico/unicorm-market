//! Preserve literal normal timing and account for actual early-return body work.
use super::{CONTEXT, Recorder, matches, owner, state};
use crate::observation_pipeline::CaptureBindingFailureReason;
use std::time::Instant;
use v2_market_observation::{TypedObservation, continuation::ProcessingClock};
use v2_runtime_core::SharedSettingsSnapshot;
pub(crate) fn ordinary_begin(s: &SharedSettingsSnapshot, value: TypedObservation, queue: u64) {
    let Some(r) = CONTEXT.get() else { return };
    owner(r, false, |o| {
        if !matches(r, s) {
            o.flags |= 1;
            return;
        }
        if o.pending.is_some() {
            o.flags |= 2;
        }
        let family = value.header.family;
        let class = state::class(value.header);
        let row = &mut o.rows[state::index(family)][class];
        row.begun += 1;
        if !row.queue.record(queue) {
            o.flags |= 4;
        }
        o.pending = Some(state::Pending {
            family,
            class,
            body: None,
            guarded: false,
            header: value.header,
            binding_seen: false,
        });
    });
}
pub(crate) fn ordinary_end(value: u64) {
    let Some(r) = CONTEXT.get() else { return };
    owner(r, false, |o| {
        let Some(p) = o.pending.as_mut() else {
            o.flags |= 8;
            return;
        };
        if p.body.replace(value).is_some() {
            o.flags |= 16;
        }
        let row = &mut o.rows[state::index(p.family)][p.class];
        row.ended += 1;
        row.paired.end();
        row.paired.complete(row.begun, value, false);
    });
}
pub(crate) struct BodyGuard {
    r: &'static Recorder,
    start: Instant,
}
pub(crate) fn ordinary_guard(
    start: Instant,
    bound: bool,
    reason: Option<CaptureBindingFailureReason>,
) -> Option<BodyGuard> {
    let r = CONTEXT.get()?;
    owner(r, false, |o| {
        let Some(p) = o.pending.as_mut() else {
            o.flags |= 2048;
            return;
        };
        if std::mem::replace(&mut p.binding_seen, true) {
            o.flags |= 4096;
            return;
        }
        let row = &mut o.rows[state::index(p.family)][p.class];
        row.capture_bound += u64::from(bound);
        row.capture_unbound += u64::from(!bound);
        if !bound {
            if o.unbound.len() == o.unbound.capacity() {
                o.flags |= 8192;
            } else {
                o.unbound.push((p.header, row.begun, reason));
            }
        }
        row.paired.begin();
    });
    Some(BodyGuard { r, start })
}
impl Drop for BodyGuard {
    fn drop(&mut self) {
        owner(self.r, false, |o| {
            let Some(p) = o.pending.as_mut() else {
                o.flags |= 32;
                return;
            };
            let row = &mut o.rows[state::index(p.family)][p.class];
            if std::thread::panicking() {
                row.interrupted += 1;
                o.flags |= 64;
            }
            if p.body.is_none() {
                p.body = Some(self.start.elapsed().as_micros() as u64);
                row.early += 1;
                row.ended += 1;
                row.paired.end();
                row.paired.complete(row.begun, p.body.unwrap(), true);
            }
            p.guarded = true;
        });
    }
}
pub(crate) fn ordinary_complete(clock: &Option<ProcessingClock>) {
    let Some(r) = CONTEXT.get() else { return };
    owner(r, false, |o| {
        let Some(p) = o.pending.take() else {
            o.flags |= 128;
            return;
        };
        if !p.guarded || !p.binding_seen {
            o.flags |= 256;
        }
        let row = &mut o.rows[state::index(p.family)][p.class];
        if let Some(body) = p.body {
            if !row.body.record(body) {
                o.flags |= 512;
            }
        } else {
            o.flags |= 1024;
        }
        row.completed += 1;
        row.burst += u64::from(state::burst(r.epoch.get()));
        if clock
            .as_ref()
            .and_then(|c| c.current_fence().ok())
            .is_some()
        {
            o.fenced += 1;
        } else {
            o.unfenced += 1;
        }
    });
}
