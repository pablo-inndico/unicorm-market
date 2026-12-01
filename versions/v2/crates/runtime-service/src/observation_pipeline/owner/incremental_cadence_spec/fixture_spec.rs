//! Reuse the accepted actual-owner constructor and native teardown unchanged.
use super::*;
use crate::observation_pipeline::{
    ingress::IngressOutcome, status::point_currency_spec::fixture::bound_item,
};
use std::sync::atomic::Ordering;
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

struct Trace {
    times: [Option<Instant>; 128],
    len: usize,
    overflow: bool,
}
thread_local! { static TRACE:std::cell::RefCell<Option<Trace>>=const { std::cell::RefCell::new(None) }; }
pub(super) struct TraceScope;
impl Drop for TraceScope {
    fn drop(&mut self) {
        TRACE.with(|v| *v.borrow_mut() = None);
    }
}
pub(super) fn begin_trace() -> TraceScope {
    TRACE.with(|v| {
        assert!(v.borrow().is_none());
        *v.borrow_mut() = Some(Trace {
            times: [None; 128],
            len: 0,
            overflow: false,
        });
    });
    TraceScope
}
pub(super) fn note_attempt() {
    TRACE.with(|v| {
        if let Some(t) = v.borrow_mut().as_mut() {
            if t.len == t.times.len() {
                t.overflow = true;
            } else {
                t.times[t.len] = Some(Instant::now());
                t.len += 1;
            }
        }
    });
}
pub(super) fn trace_len() -> usize {
    TRACE.with(|v| v.borrow().as_ref().unwrap().len)
}
pub(super) fn trace() -> Vec<Instant> {
    TRACE.with(|v| {
        let v = v.borrow();
        let t = v.as_ref().unwrap();
        assert!(!t.overflow, "attempt trace overflow");
        t.times[..t.len].iter().map(|v| v.unwrap()).collect()
    })
}

pub(super) fn run(work: impl FnOnce(&mut OwnerState)) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.reference_price_bridge = true;
    c.observation_policy.current_open_interest_bridge = true;
    c.observation_policy.funding_policy_sampler_enabled = true;
    c.observation_policy.high_rate_queue_capacity = 128;
    let s = SettingsPort::new().apply(c).unwrap();
    let finished = owner_fixture::with_owner(s, true, work);
    assert!(
        finished.owner_created && finished.joined && finished.cleanup_ok,
        "actual owner teardown must finish"
    );
    finished.result.unwrap();
}
pub(super) fn trades(
    s: &SharedSettingsSnapshot,
    n: u64,
) -> Vec<crate::observation_pipeline::mapper::ObservationWorkItem> {
    let now = crate::now_us() - 1_000;
    let mut rows = owner_fixture::prepared(s, 1..=n);
    for item in &mut rows {
        item.observation.header.sample.event_time_us += now;
        item.observation.header.sample.receive_time_us += now;
    }
    rows
}
pub(super) fn apply(
    owner: &mut OwnerState,
    item: crate::observation_pipeline::mapper::ObservationWorkItem,
) {
    assert_eq!(owner.ingress.try_publish(item), IngressOutcome::Accepted);
    owner.current = Some(owner.receiver.try_next().unwrap());
    assert!(owner.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
}
pub(super) fn item(
    owner: &OwnerState,
    payload: ObservationPayload,
    seq: u64,
    time: u64,
) -> crate::observation_pipeline::mapper::ObservationWorkItem {
    let (route, epoch) = match payload.family() {
        ObservationFamily::ReferencePrice => (SourceRoute::MarkPrice, 7),
        ObservationFamily::CurrentOpenInterest => (SourceRoute::CurrentOpenInterest, 3),
        ObservationFamily::FundingPolicy => (SourceRoute::FundingPolicy, 1),
        _ => panic!("declared fixture family"),
    };
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        route,
        IdentityProvenance::PayloadVerified,
        epoch,
        owner.settings.revision(),
        owner.settings.fingerprint(),
    );
    let raw = Observation::new(
        ObservationHeader::new(
            payload.data_class(),
            payload.family(),
            ProviderSampleIdentity::new(source, seq, time, time).unwrap(),
            [],
        ),
        payload,
    );
    bound_item(&owner.ingress, &owner.settings, raw)
}
pub(super) fn seed(owner: &mut OwnerState) -> u64 {
    let base = crate::now_us() - 1_000;
    apply(owner, trades(&owner.settings, 1).pop().unwrap());
    let mark = item(
        owner,
        ObservationPayload::ReferencePrice {
            mark_price: 101.0,
            index_price: Some(100.0),
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: None,
        },
        1,
        base + 2,
    );
    apply(owner, mark);
    for (seq, quantity) in [(1, 10.0), (2, 12.0)] {
        let oi = item(
            owner,
            ObservationPayload::CurrentOpenInterest {
                open_interest_base: quantity,
                requested_cadence_us: owner.settings.candidate().open_interest_poll_us,
                observed_cadence_us: Some(1),
                rate_limited: false,
            },
            seq,
            base + 2 + seq,
        );
        apply(owner, oi);
    }
    assert_eq!(owner.rpi_trade.metrics().len(), 2);
    assert!(
        owner
            .rpi_trade
            .metrics()
            .iter()
            .all(|m| m.value == Some(0.25)),
        "healthy seeded quantity/share"
    );
    let coverage = owner.rpi_trade.coverage().unwrap();
    assert_eq!(
        (coverage.retained_samples, coverage.complete_samples),
        (1, 1)
    );
    base
}

pub(super) fn burst(blocked: bool) {
    run(|owner| {
        const N: u64 = 64;
        let shared = owner.settings.clone();
        let probe = owner.cache.attach_probe(shared.clone()).unwrap();
        let cache = owner.cache.clone();
        let running = owner.running.clone();
        for item in trades(&shared, N) {
            assert_eq!(
                owner.ingress.try_publish(item),
                crate::observation_pipeline::ingress::IngressOutcome::Accepted
            );
        }
        owner.last_publish = Instant::now() - Duration::from_secs(1);
        let _trace = begin_trace();
        let mut ordinary_prefix = None;
        let mut processed = 0;
        let started = Instant::now();
        let mut observe = |point| {
            if point == OwnerPoint::LoopStart && processed == N {
                ordinary_prefix = Some(trace_len());
            }
            if point == OwnerPoint::AfterOrdinary {
                processed += 1;
                if processed == N {
                    running.store(false, Ordering::Release);
                } else if processed.is_multiple_of(16) {
                    std::thread::sleep(Duration::from_micros(12_000));
                }
            }
        };
        if blocked {
            cache.with_read_lock_for_test(|| owner.run(&mut observe));
        } else {
            owner.run(&mut observe);
        }
        let elapsed = started.elapsed();
        let stats = probe.statistics().unwrap();
        let times = trace();
        assert_eq!(
            times.len() as u64,
            stats.attempts,
            "actual attempt trace and cache probe agree"
        );
        let ordinary_prefix = ordinary_prefix.expect("actual stop boundary must be observed");
        assert!(
            ordinary_prefix >= 4,
            "exercise startup and multiple ordinary cadence intervals"
        );
        for pair in times[..ordinary_prefix].windows(2) {
            assert!(
                pair[1].duration_since(pair[0]) >= Duration::from_micros(10_000),
                "ordinary attempts shared the same cadence interval"
            );
        }
        assert_eq!(processed, N);
        assert_eq!(stats.ordinary_units, N);
        assert!(!stats.mixed && !stats.saturated);
        assert_eq!(
            owner
                .families
                .iter()
                .find(|r| r.family == F::ExecutedTrade)
                .unwrap()
                .observed,
            N
        );
        let bound = 2 + u64::try_from(elapsed.as_micros() / 10_000).unwrap();
        if blocked {
            assert_eq!(stats.publications, 0);
            assert!(
                stats.attempts <= bound,
                "busy observer rebuilt {} snapshots for {}us; cadence bound {bound}",
                stats.attempts,
                elapsed.as_micros()
            );
            owner.publish();
            assert!(
                !owner.dirty,
                "next explicit boundary can recover after reader release"
            );
        } else {
            assert!(stats.publications >= 4 && stats.publications <= bound);
        }
        let held = cache.try_snapshot().unwrap();
        for _ in 0..32 {
            let consumer = cache.try_snapshot().unwrap();
            assert!(Arc::ptr_eq(&held, &consumer));
        }
        assert!(Arc::ptr_eq(&owner.settings, &shared));
    });
}
