#![allow(dead_code)]
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::*;
pub const NOW: u64 = 4_000_000_000;
pub fn stamp(owner: InputOwner, route: &str) -> Arc<SourceStamp> {
    Arc::new(SourceStamp {
        current: SourceWatermark {
            owner,
            instrument: "BTCUSDT".into(),
            route: route.into(),
            generation: 1,
            sequence: 20,
            valid: true,
        },
        event_at_us: NOW,
        received_at_us: NOW,
        calculated_at_us: NOW,
        published_at_us: NOW,
        publication_revision: 20,
        window_generation: Some(1),
    })
}
pub fn fixture() -> (Arc<AnalysisInputView>, AnalysisReadContext) {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let policy = settings.operation_profile().policy;
    let mut c = ContextAggregator::from_settings(Some(settings.clone())).snapshot();
    for (f, window) in [
        (&mut c.fast, policy.fast_window_us),
        (&mut c.slow, policy.slow_window_us),
    ] {
        *f = ContextFeatures {
            window_us: window,
            observations: 20,
            expected_samples: 20,
            missing_samples: 0,
            sample_coverage_bps: 10000,
            covered_duration_us: window,
            latest_source_age_us: 0,
            coverage_bps: 10000,
            ready: true,
            valid_book: true,
            mid_price: Some(10000.),
            microprice: Some(10000.),
            spread_bps: Some(2.),
            depth_imbalance: Some(0.25),
            realized_volatility_bps: Some(3.),
        };
    }
    c.last_tick_us = NOW;
    c.last_sample_index = Some(NOW / policy.decision_cadence_us);
    c.latest_source_age_us = 0;
    let region = Some(BookRegion {
        bid_levels: 1000,
        ask_levels: 1000,
        farthest_bid: 9000.,
        farthest_ask: 11000.,
    });
    let context = ContextPublication {
        sampled: None,
        settings: settings.clone(),
        snapshot: Arc::new(c),
        source: Some(stamp(InputOwner::Context, "canonical-context")),
        region,
    };
    let mut e = EvidenceSnapshot::unavailable();
    e.revision = 20;
    e.generated_at_us = NOW;
    e.source_revision = settings.revision();
    e.source_fingerprint = settings.fingerprint();
    let family =
        |family, route: &str, definition: &str, name: &str, value, unit| EvidenceFamilySnapshot {
            family,
            lifecycle: EvidenceLifecycle::QualityVerified,
            authority: EvidenceAuthority::Authoritative,
            source: route.into(),
            event_time_us: NOW,
            receive_time_us: NOW,
            freshness_us: 0,
            coverage_bps: 10000,
            limitation: "native fixture".into(),
            definition_version: definition.into(),
            quality: EvidenceQuality {
                observation_span_us: policy.fast_window_us,
                temporal_coverage_bps: 10000,
                sample_coverage_bps: 10000,
                rank_coverage_bps: 10000,
                sequence_continuous: true,
                warmup_complete: true,
                ..EvidenceQuality::default()
            },
            metrics: vec![EvidenceMetric {
                name: name.into(),
                value: Some(value),
                unit,
            }],
        };
    e.executed_flow = family(
        EvidenceFamily::ExecutedFlow,
        "futures-aggressor-trade",
        "executed-flow-v1",
        "buy_sell_imbalance",
        -0.5,
        MeasurementUnit::Ratio,
    );
    e.liquidity = family(
        EvidenceFamily::LiquidityDynamics,
        "canonical-book",
        "liquidity-dynamics-v1",
        "multi_level_ofi_quote",
        42.,
        MeasurementUnit::QuoteAmount,
    );
    let flow = stamp(InputOwner::ExecutedFlow, &e.executed_flow.source);
    let current = stamp(InputOwner::Liquidity, &e.liquidity.source);
    let mut prev = (*current).clone();
    prev.current.sequence = 19;
    prev.event_at_us -= 1;
    prev.received_at_us -= 1;
    prev.calculated_at_us -= 1;
    prev.published_at_us -= 1;
    prev.publication_revision = 19;
    let sources = vec![
        context.source.as_ref().unwrap().current.clone(),
        flow.current.clone(),
        current.current.clone(),
    ];
    let evidence = EvidencePublication {
        settings: settings.clone(),
        snapshot: Arc::new(e),
        executed: Some(EvidenceLineage {
            current: flow,
            previous: None,
            window_us: policy.fast_window_us,
            region: None,
        }),
        liquidity: Some(EvidenceLineage {
            current,
            previous: Some(Arc::new(prev)),
            window_us: policy.fast_window_us,
            region,
        }),
    };
    (
        Arc::new(AnalysisInputView {
            schema_version: 1,
            measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            settings: settings.clone(),
            assessed_at_us: NOW,
            context: Some(context),
            evidence: Some(evidence),
            book: None,
        }),
        AnalysisReadContext {
            settings,
            as_of_us: NOW,
            sources,
            available_bytes: 1024 * 1024,
        },
    )
}
