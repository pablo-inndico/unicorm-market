//! Test-only causal queue observations; existing data and clocks remain untouched.
#[path = "queue_owner/types.rs"]
mod types;
pub(crate) use types::*;
#[path = "queue_owner/bounds.rs"]
mod bounds;
pub(crate) use bounds::derive;
#[path = "queue_owner/logic.rs"]
mod logic;
pub(crate) use logic::State;

use crate::observation_pipeline::mapper::{ObservationWorkItem, monotonic_now_us};
use std::sync::{OnceLock, atomic::Ordering};
use v2_runtime_core::SharedSettingsSnapshot;
#[path = "queue_owner/control.rs"]
mod control;
pub(crate) use control::{ControlView, Mode};
#[path = "queue_owner/recorder.rs"]
mod recorder;
use recorder::Recorder;
static CONTEXT: OnceLock<Recorder> = OnceLock::new();
/// State's fixed Box is measured by the existing requested-Rust allocator ledger.
pub(crate) const STORAGE_BYTES: usize = std::mem::size_of::<OnceLock<Recorder>>();
#[derive(Debug)]
pub(crate) struct View {
    pub clock_mode: ClockMode,
    pub data: Option<Summary>,
    pub target: Option<Record>,
    pub busy: u64,
    pub owner_dropped: u64,
    pub capture_lost: u64,
    pub capture_disconnected: bool,
    pub bad_scope: u64,
    pub poisoned: bool,
    pub saturated: bool,
    pub observed_ages: u64,
    pub actual_age_max_us: Option<u64>,
    pub control: ControlView,
}

pub(crate) fn configure(settings: SharedSettingsSnapshot, mode: Mode) -> bool {
    CONTEXT.set(Recorder::new(settings, mode)).is_ok()
}
/// Explicit sustained diagnostics only; no default/standard activation.
pub(crate) fn configure_campaign(settings: SharedSettingsSnapshot) -> bool {
    CONTEXT.set(Recorder::new_campaign(settings)).is_ok()
}
/// Timestamp-only diagnostics, selected cold before actors; FULL defaults stay intact.
pub(crate) fn configure_wall_campaign(settings: SharedSettingsSnapshot) -> bool {
    let mut recorder = Recorder::new_campaign(settings);
    recorder.clock_mode = ClockMode::WallOnly;
    CONTEXT.set(recorder).is_ok()
}

pub(crate) const CAMPAIGN_EVENT_CAPACITY: usize = campaign::CAPACITY;
pub(crate) const CAMPAIGN_FLOW_CAPACITY: usize = campaign::SHARDS * FLOW_CAPACITY;

fn clock_point() -> Point {
    clock::point_at(
        CONTEXT.get().map_or(ClockMode::Full, |r| r.clock_mode),
        monotonic_now_us(),
        super::actual_owner::cpu_now,
    )
}

fn work_key(item: &ObservationWorkItem) -> Option<Key> {
    use super::body_owner::Identity;
    use v2_market_observation::ObservationPayload as P;
    let identity = match item.observation.payload {
        P::TopTraderPositionRatioDetails(d) => Identity::Reported {
            request: d.request_sequence,
            period_end_us: d.period_end_us,
        },
        P::TopTraderPositionQuality(q) => Identity::Quality {
            assessment: q.assessment_sequence,
            kind: q.kind,
            request: q.request_sequence,
        },
        _ => return None,
    };
    Some(Key {
        header: item.observation.header,
        identity,
        constructed: Stamp {
            at_us: item.admitted_at_us,
            domain: ClockDomain::MapperMonotonic,
        },
    })
}
pub(crate) struct SendSpan {
    key: Key,
    settings: SharedSettingsSnapshot,
    attempt: u64,
    before: Point,
}
pub(crate) fn send_begin(item: &ObservationWorkItem) -> Option<SendSpan> {
    let r = CONTEXT.get()?;
    if !r.scope(&item.settings) {
        return None;
    }
    let key = work_key(item)?;
    if matches!(
        key.identity,
        super::body_owner::Identity::Reported { request: 3, .. }
    ) {
        if let Some(old) = r.target.get() {
            if *old != key {
                r.inc(&r.bad_scope);
            }
        } else {
            r.target.set(key).ok();
        }
    }
    r.control.before_send(key);
    let attempt = match r
        .serial
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
    {
        Ok(v) => v + 1,
        Err(_) => {
            r.saturated.store(true, Ordering::Relaxed);
            return None;
        }
    };
    Some(SendSpan {
        key,
        settings: item.settings.clone(),
        attempt,
        before: clock_point(),
    })
}
pub(crate) fn send_end(span: Option<SendSpan>, outcome: SendOutcome) {
    let (Some(r), Some(span)) = (CONTEXT.get(), span) else {
        return;
    };
    if outcome == SendOutcome::Accepted {
        r.control.before_return_point(span.key);
    }
    let after = clock_point();
    let _ = r.capture(
        &span.settings,
        Event::Send {
            key: span.key,
            attempt: Attempt {
                serial: span.attempt,
                span: Bracket {
                    before: span.before,
                    after,
                },
            },
            outcome,
        },
    );
    if outcome == SendOutcome::Accepted {
        r.control.accepted(span.key, after);
    }
}
pub(crate) fn pop_begin(index: usize) -> Option<Point> {
    let r = CONTEXT.get()?;
    if index
        != usize::from(v2_market_observation::ObservationFamily::TopTraderPositionRatio.code() - 1)
    {
        return None;
    }
    r.control.before_pop();
    Some(clock_point())
}
pub(crate) fn pop_end(before: Option<Point>, item: &ObservationWorkItem) {
    let (Some(r), Some(before)) = (CONTEXT.get(), before) else {
        return;
    };
    let after = clock_point();
    if !r.scope(&item.settings) {
        return;
    }
    let Some(key) = work_key(item) else {
        return;
    };
    let _ = r.capture(
        &item.settings,
        Event::Pop {
            key,
            span: Bracket { before, after },
        },
    );
}
pub(crate) fn age(item: &ObservationWorkItem, observed_us: u64, literal_us: u64) {
    let Some(r) = CONTEXT.get() else {
        return;
    };
    let Some(key) = work_key(item) else {
        return;
    };
    if !r.scope(&item.settings) {
        return;
    }
    let observed = clock::point_at(r.clock_mode, observed_us, super::actual_owner::cpu_now);
    let owner = r.owner_snapshot();
    r.inc(&r.age_count);
    r.age_max.fetch_max(literal_us, Ordering::Relaxed);
    let _ = r.capture(
        &item.settings,
        Event::Age {
            key,
            value: Age {
                observed,
                literal_us,
            },
            owner,
        },
    );
    r.control.age(key);
}
pub(crate) fn owner_mark(settings: &SharedSettingsSnapshot, activity: Activity) {
    let Some(r) = CONTEXT.get() else {
        return;
    };
    if !r.scope(settings) {
        return;
    }
    let point = clock_point();
    match r.history.try_lock() {
        Ok(mut h) => {
            let Some(next) = h.total.checked_add(1) else {
                r.saturated.store(true, Ordering::Relaxed);
                return;
            };
            let index = (h.total % OWNER_WINDOW as u64) as usize;
            h.marks[index] = Some(OwnerMark { activity, point });
            h.total = next;
        }
        Err(_) => r.inc(&r.owner_dropped),
    }
}
pub(crate) fn arm() {
    if let Some(r) = CONTEXT.get() {
        r.control.arm();
    }
}
pub(crate) fn release() {
    if let Some(r) = CONTEXT.get() {
        r.control.cancel();
    }
}
pub(crate) fn snapshot() -> Option<View> {
    let r = CONTEXT.get()?;
    // Caller has joined the actual workers; reduce each captured event once.
    let drained = r.drain();
    let data = drained.and_then(|_| r.summary());
    let target = drained.and_then(|_| r.target.get().and_then(|key| r.matched_record(*key)));
    let count = r.age_count.load(Ordering::Relaxed);
    Some(View {
        clock_mode: r.clock_mode,
        data,
        target,
        busy: r.busy.load(Ordering::Relaxed),
        owner_dropped: r.owner_dropped.load(Ordering::Relaxed),
        capture_lost: r.capture_lost.load(Ordering::Relaxed),
        capture_disconnected: r.capture_disconnected.load(Ordering::Relaxed),
        bad_scope: r.bad_scope.load(Ordering::Relaxed),
        poisoned: r.poisoned.load(Ordering::Relaxed),
        saturated: r.saturated.load(Ordering::Relaxed),
        observed_ages: count,
        actual_age_max_us: (count > 0).then(|| r.age_max.load(Ordering::Relaxed)),
        control: r.control.view(),
    })
}

#[path = "queue_owner/bounds_spec.rs"]
mod bounds_spec;
#[path = "queue_owner/spec_fixture.rs"]
mod spec_fixture;

#[path = "queue_owner/spec.rs"]
mod spec;

#[path = "queue_owner/campaign.rs"]
mod campaign;
#[path = "queue_owner/campaign_spec.rs"]
mod campaign_spec;

#[path = "queue_owner/clock.rs"]
mod clock;
pub(crate) use clock::ClockMode;
#[path = "queue_owner/clock_spec.rs"]
mod clock_spec;
