//! New resource-policy proof only; no historical or real outcomes are generated.
use std::sync::Arc;
use v2_runtime_core::*;
fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
#[test]
fn active_flow_resources_survive_settings_loss_and_explicit_replay() {
    let s = settings();
    let resources = EvidenceResourcePolicy::ActiveWindowV1;
    let mut stage = MarketEvidenceStage::with_resources(Some(s.clone()), resources);
    assert!(Arc::ptr_eq(stage.settings_snapshot().unwrap(), &s));
    let mut next = s.candidate().clone();
    next.operation_horizon_us = 300_000_000;
    let changed = SettingsPort::new().apply(next).unwrap();
    stage.apply_settings_snapshot(changed.clone());
    assert_eq!(stage.resource_policy(), resources);
    assert!(Arc::ptr_eq(stage.settings_snapshot().unwrap(), &changed));
    stage.observe_loss(500, 1);
    assert_eq!(stage.resource_policy(), resources);
    let envelope = stage.replay_envelope();
    assert_eq!(
        MarketEvidenceStage::from_replay_envelope(envelope.clone()).resource_policy(),
        resources
    );
    assert_eq!(
        MarketEvidenceStage::from_replay_policy(envelope.calculation).resource_policy(),
        EvidenceResourcePolicy::LegacyV1
    );
}
#[test]
fn legacy_constructor_and_replay_keep_original_capacity() {
    let stage = MarketEvidenceStage::from_settings(Some(settings()));
    assert_eq!(stage.resource_policy().executed_flow_capacity(), 4096);
    assert_eq!(
        EvidenceResourcePolicy::ActiveWindowV1.executed_flow_capacity(),
        131072
    );
    assert_eq!(
        stage.resource_policy().version(),
        "evidence-resources-legacy-v1"
    );
}
#[test]
fn measured_busy_window_fits_active_resources_but_overflow_stays_explicit() {
    let mut flow = ExecutedFlowCalculator::with_resource_policy(
        120_000_000,
        EvidenceResourcePolicy::ActiveWindowV1,
    );
    let mut trade = AggressorTradeEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".into(),
            sequence: 1,
            event_time_us: 1,
            receive_time_us: 1,
            source_revision: 1,
            source_fingerprint: 1,
        },
        side: AggressorSide::Buy,
        price: 100.,
        quantity: 1.,
    };
    for i in 0..65000 {
        trade.source.sequence = i + 1;
        trade.source.event_time_us = 1 + i * 1846;
        trade.source.receive_time_us = trade.source.event_time_us;
        flow.observe(&trade);
    }
    let quality = flow.snapshot(trade.source.event_time_us, 3_000_000).quality;
    assert!(!quality.source_limited);
    assert_eq!(quality.sample_coverage_bps, 10000);
    assert!(quality.warmup_complete);
    assert_eq!(flow.retained_events(), 65000);
    let allocated = flow.allocated_event_capacity();
    for i in 65000..131073 {
        trade.source.sequence = i + 1;
        flow.observe(&trade);
    }
    assert_eq!(flow.retained_events(), 131072);
    assert_eq!(
        flow.allocated_event_capacity(),
        allocated,
        "overflow cannot double the ring allocation"
    );
    assert!(
        flow.snapshot(trade.source.event_time_us, 3_000_000)
            .quality
            .source_limited
    );
}
