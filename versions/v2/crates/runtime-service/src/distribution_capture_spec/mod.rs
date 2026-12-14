//! Finite timing characterizations only; no production instrumentation or gates.
use super::*;
use v2_runtime_core::{LatencyDistribution, LatencyReadiness, LatencyWindow, SessionRuntime};
mod publication;

fn emit(
    name: &str,
    value: LatencyDistribution,
    bookends: &str,
    quality: &str,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
) {
    println!(
        "TIMING_CATEGORY {}",
        serde_json::json!({"category":name,"unit":"us",
        "bookends":bookends,"clock":"declared local timestamps or monotonic Instant",
        "input_origin":"controlled local fixture, not Binance","source_quality":quality,
        "revision":settings.revision(),"fingerprint":settings.fingerprint(),
        "count":value.count,"capacity":value.capacity,"current_us":value.current_us,
        "p50_us":value.p50_us,"p95_us":value.p95_us,"p99_us":value.p99_us,
        "max_us":value.max_us,"readiness":value.readiness.as_str(),
        "rejected_samples":value.rejected_samples,
        "quantile":"existing LatencyWindow ceil((n-1)*p/100) index; bounded window",
        "resolution":"microsecond floor; zero can mean sub-microsecond work"})
    );
}
fn sample(window: &mut LatencyWindow, started: Instant) {
    window.observe(u64::try_from(started.elapsed().as_micros()).unwrap());
}

#[test]
#[ignore = "scope350 finite distribution characterization; run once explicitly"]
fn record_actual_canonical_and_local_source_clock_states() {
    let settings = settings_with_trade_bridge(true);
    let port = SettingsPort::new();
    let mut runtime = SessionRuntime::new(port, 128);
    runtime.apply_settings_snapshot(settings.clone());
    let before = runtime.coordinator_snapshot();
    assert_eq!(
        before.source_receive_latency.readiness,
        LatencyReadiness::NoSamples
    );
    assert_eq!(before.source_receive_latency.p95_us, None);
    emit(
        "source_receive",
        before.source_receive_latency,
        "supplied source event -> receipt",
        "UNAVAILABLE: no local inputs yet; no public provider requested",
        &settings,
    );
    let mut body = LatencyWindow::new(64);
    for seq in 1..=64 {
        let mut event = accepted_trade_at(&settings, seq);
        let now = crate::now_us();
        let MarketEvent::AggressorTrade(trade) = &mut event else {
            unreachable!()
        };
        trade.source.receive_time_us = now;
        trade.source.event_time_us = now.checked_sub(5).unwrap();
        let started = Instant::now();
        assert_eq!(
            runtime.accept_market_input(&event).unwrap(),
            v2_runtime_core::MarketApplyOutcome::Accepted
        );
        sample(&mut body, started);
        if seq == 1 {
            let value = runtime.coordinator_snapshot().source_receive_latency;
            assert_eq!(value.readiness, LatencyReadiness::Warming);
            emit(
                "source_receive",
                value,
                "local fixture source event -> receipt, fixed5us input age",
                "WARMING local clock contract; not measured provider network",
                &settings,
            );
        }
    }
    let core = runtime.coordinator_snapshot();
    assert_eq!(core.source_receive_latency.count, 64);
    assert_eq!(core.source_receive_latency.p95_us, Some(5));
    assert_eq!(core.canonical_processing_latency.count, 64);
    emit(
        "source_receive",
        core.source_receive_latency,
        "supplied local event -> receipt; fixed5us fixture age",
        "CONTROLLED clocks, not public network performance",
        &settings,
    );
    emit(
        "canonical",
        core.canonical_processing_latency,
        "actual local receipt -> SessionRuntime internally stamped canonical time",
        "CONTROLLED trade-only population; not L1000/load qualification",
        &settings,
    );
    emit(
        "canonical_call_wall",
        body.distribution(),
        "before actual accept_market_input -> returned accepted result",
        "Monotonic full-call wall; distinct from coordinator timestamp interval",
        &settings,
    );
    let mut event = accepted_trade_at(&settings, 65);
    let MarketEvent::AggressorTrade(trade) = &mut event else {
        unreachable!()
    };
    trade.source.receive_time_us = crate::now_us();
    trade.source.event_time_us = trade.source.receive_time_us + 1_000_000;
    runtime.accept_market_input(&event).unwrap();
    let skew = runtime.coordinator_snapshot().source_receive_latency;
    assert_eq!(skew.readiness, LatencyReadiness::ClockSkew);
    assert_eq!(skew.current_us, None);
    assert_eq!(skew.rejected_samples, 1);
    emit(
        "source_receive",
        skew,
        "one intentionally future local source timestamp rejected",
        "CLOCK_SKEW control; prior64 valid samples retained, not zero-filled",
        &settings,
    );
}
