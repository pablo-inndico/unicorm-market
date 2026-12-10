use super::*;
use crate::{
    RuntimeState, evidence_pipeline::EvidencePipeline, operator_projection::OperatorProjection,
};
use v2_runtime_core::{
    FileSettingsRepository, MarketVisualSnapshot, decode_operator_snapshot,
    encode_operator_snapshot,
};

struct Fixture {
    pipeline: Option<ObservationPipeline>,
    settings: v2_runtime_core::SharedSettingsSnapshot,
    port: SettingsPort,
}
impl Fixture {
    fn new() -> Self {
        let port = SettingsPort::new();
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        crate::online_settings::stage_memory_only(&mut c);
        c.observation_policy.executed_trade_bridge = true;
        c.observation_policy.operator_appendix_enabled = true;
        let settings = port.apply(c).unwrap();
        let pipeline = ObservationPipeline::new();
        apply_settings_with_retry(&pipeline, &settings);
        Self {
            pipeline: Some(pipeline),
            settings,
            port,
        }
    }
    fn pipeline(&self) -> &ObservationPipeline {
        self.pipeline.as_ref().unwrap()
    }
    fn publish(
        &self,
        seq: u64,
    ) -> (
        std::sync::Arc<v2_market_observation::ObservationSnapshot>,
        Instant,
    ) {
        let now = crate::now_us();
        let mut event = accepted_trade_at(&self.settings, seq);
        let MarketEvent::AggressorTrade(trade) = &mut event else {
            unreachable!()
        };
        trade.source.receive_time_us = now;
        trade.source.event_time_us = now - 5;
        trade.quantity = 2.0;
        let rich = rich_companion(&self.settings, 3, seq, now, 2.0, Some(1.0));
        assert_eq!(trade.quantity.to_bits(), rich.total_quantity.to_bits());
        let started = Instant::now();
        assert_eq!(
            self.pipeline().try_publish_accepted_with_companion(
                &event,
                Some(AggregateTradeCompanionDisposition::Available(rich)),
                &self.settings
            ),
            IngressOutcome::Accepted
        );
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            if let Some(s) = self.pipeline().snapshot()
                && s.families
                    .iter()
                    .any(|f| f.family == ObservationFamily::ExecutedTrade && f.last_sequence == seq)
                && s.metrics.iter().any(|m| {
                    m.identity.metric == MetricId::RpiExecutedQuantity
                        && m.value == Some(seq as f64)
                })
            {
                return (s, started);
            }
            assert!(
                Instant::now() < deadline,
                "matching sequence and cumulative metric did not publish"
            );
            std::thread::yield_now();
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(pipeline) = self.pipeline.take() {
            let completion = pipeline.active_completion();
            let joined = pipeline.active_owner_joined_for_test();
            drop(pipeline);
            let deadline = Instant::now() + Duration::from_secs(2);
            while !(joined() && completion.finished()) && Instant::now() < deadline {
                std::thread::yield_now();
            }
            if !std::thread::panicking() {
                assert!(
                    joined() && completion.finished(),
                    "actual observation owner cleanup missing"
                );
            }
        }
    }
}
#[test]
#[ignore = "scope350 finite distribution characterization; run once explicitly"]
fn record_observed_matching_metric_publication_upper_bounds() {
    let fixture = Fixture::new();
    let mut timings = LatencyWindow::new(32);
    let mut qualities = std::collections::BTreeSet::new();
    for seq in 1..=32 {
        let (s, started) = fixture.publish(seq);
        sample(&mut timings, started);
        assert_eq!(
            (s.settings_revision, s.settings_fingerprint),
            (fixture.settings.revision(), fixture.settings.fingerprint())
        );
        let f = s
            .families
            .iter()
            .find(|f| f.family == ObservationFamily::ExecutedTrade)
            .unwrap();
        qualities.insert(format!("{:?}", f.availability));
        assert_eq!(f.lost, 0);
    }
    assert_eq!(timings.distribution().count, 32);
    emit(
        "metric_ready",
        timings.distribution(),
        "before rich-trade admission -> first observed matching sequence AND cumulative metric; observer-inclusive upper bound",
        &format!(
            "Actual family availability {qualities:?}; includes cadence/observer scheduling, not pure CPU"
        ),
        &fixture.settings,
    );
}
#[test]
#[ignore = "scope350 finite distribution characterization; run once explicitly"]
fn record_verified_composite_operator_publication() {
    let fixture = Fixture::new();
    fixture.publish(1);
    let mut runtime = v2_runtime_core::SessionRuntime::new(fixture.port.clone(), 128);
    runtime.apply_settings_snapshot(fixture.settings.clone());
    let state = RuntimeState {
        runtime,
        settings: fixture.port.clone(),
        staged: fixture.settings.candidate().clone(),
        repository: FileSettingsRepository::new("unused-timing-settings.snapshot"),
        status: "timing".into(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: false,
    };
    let first = crate::operator_snapshot::snapshot(
        &state,
        MarketVisualSnapshot::unavailable(120_000_000),
        0,
    );
    let state = Mutex::new(state);
    let published = RwLock::new(first);
    let projection = OperatorProjection::start();
    let evidence = EvidencePipeline::start(8);
    let mut timings = LatencyWindow::new(128);
    let mut delayed = 0;
    for _ in 0..128 {
        let started = Instant::now();
        let done = crate::workers_observer::try_refresh_operator_snapshot(
            &state,
            &projection,
            &evidence,
            &published,
            fixture.pipeline(),
        );
        let elapsed = u64::try_from(started.elapsed().as_micros()).unwrap();
        if !done {
            delayed += 1;
            continue;
        }
        let current = published.read().unwrap();
        assert_eq!(
            current.applied_fingerprint,
            Some(fixture.settings.fingerprint())
        );
        assert!(
            current
                .observation_appendix
                .as_ref()
                .is_some_and(|a| a.starts_with("obs1:"))
        );
        let wire = encode_operator_snapshot(&current);
        let decoded = decode_operator_snapshot(&wire).unwrap();
        assert_eq!(decoded.observation_appendix, current.observation_appendix);
        timings.observe(elapsed);
    }
    let v = timings.distribution();
    assert!(v.count > 0);
    assert_eq!(v.count + delayed, 128);
    emit(
        "operator_publication",
        v,
        "before actual composite publisher -> returned successful cache update; complete identity/appendix/wire verified outside elapsed",
        &format!(
            "128fixed attempts; {delayed}delayed not retried; partial trade-only source profile, not all-source/load; no console I/O"
        ),
        &fixture.settings,
    );
}
