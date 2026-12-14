use super::*;
use crate::observation::{BaseCaptureRunId, ObservationRecord, TopTraderPositionRecordContext};
use v2_market_observation::{
    positioning::top_position::{
        TOP_TRADER_POSITION_PERIOD_US as P, TopTraderPositionRatioDetails,
        quality::{
            TopTraderPositionQuality, TopTraderPositionQualityKind as K,
            TopTraderPositionSamplerTelemetry,
        },
        state::TopTraderPositionState,
    },
    *,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
pub(in crate::observation) fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.top_trader_position_ratio_sampler = true;
    SettingsPort::new().apply(c).unwrap()
}
pub(in crate::observation) fn fact(
    s: &SharedSettingsSnapshot,
    sequence: u64,
    end: u64,
    received: u64,
    ratio: f64,
) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::TopTraderPositionRatio,
            ProviderSampleIdentity::new(source, 0, end, received).unwrap(),
            [],
        ),
        ObservationPayload::TopTraderPositionRatioDetails(TopTraderPositionRatioDetails {
            long_short_ratio: ratio,
            long_position_fraction: 0.4,
            short_position_fraction: 0.6,
            period_us: P,
            period_end_us: end,
            request_started_us: received - 1,
            request_sequence: sequence,
        }),
    )
}
pub(in crate::observation) fn quality(
    s: &SharedSettingsSnapshot,
    at: u64,
    sequence: u64,
    kind: K,
) -> TypedObservation {
    let q = TopTraderPositionQuality {
        assessment_sequence: sequence,
        assessed_at_us: at,
        kind,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: u64::from(kind == K::UnknownLineage),
        sampler_reason: None,
        telemetry: (kind == K::Healthy).then_some(TopTraderPositionSamplerTelemetry {
            last_request_sequence: 2,
            requests: 2,
            rate_limits: 0,
            queue_capacity: 2,
            queue_depth: 0,
            queue_high_water: 1,
            dropped_outputs: 0,
            backoff_us: 0,
        }),
    };
    let mut h = fact(s, 1, at, at + 1, 1.0).header;
    h.data_class = DataClass::QualityMetadata;
    h.sample.source.provenance = IdentityProvenance::RouteConfigured;
    h.sample.receive_time_us = at;
    h.limitations = q.limitations();
    assert!(q.matches_header(&h));
    Observation::new(h, ObservationPayload::TopTraderPositionQuality(q))
}
pub(in crate::observation) fn append(
    o: &mut TopTraderPositionState,
    s: &SharedSettingsSnapshot,
    rows: &mut Vec<ObservationRecord>,
    input: TypedObservation,
    at: u64,
) {
    assert!(o.apply(
        v2_market_observation::positioning::top_position::from_typed_observation(input).unwrap(),
        s,
        at
    ));
    let v = o.change_snapshot(at).unwrap();
    rows.push(ObservationRecord::with_top_position(
        input,
        v.as_metric(),
        TopTraderPositionRecordContext {
            application_ordinal: v.application_ordinal.unwrap(),
            admitted_at_us: at,
        },
    ));
}
pub(in crate::observation) fn fixture() -> (
    SharedSettingsSnapshot,
    TopTraderPositionState,
    ObservationFamilyCapture,
) {
    let s = settings();
    let mut o = TopTraderPositionState::new(s.clone());
    let mut rows = Vec::new();
    for (input, at) in [
        (quality(&s, P, 1, K::Starting), P),
        (fact(&s, 1, P, P + 10, 1.0), P + 20),
        (fact(&s, 2, 2 * P, 2 * P + 10, 4.0), 2 * P + 20),
        (quality(&s, 2 * P + 25, 2, K::Healthy), 2 * P + 25),
        (fact(&s, 3, 2 * P, 2 * P + 28, 6.0), 2 * P + 30),
        (fact(&s, 4, P, 2 * P + 29, 2.0), 2 * P + 30),
    ] {
        append(&mut o, &s, &mut rows, input, at);
    }
    (
        s,
        o,
        ObservationFamilyCapture {
            base_capture_run_id: Some(BaseCaptureRunId::new("top-position-replay-unit").unwrap()),
            records: rows,
            ..Default::default()
        },
    )
}
pub(in crate::observation) fn target(n: u64) -> TopTraderPositionReplayTarget {
    TopTraderPositionReplayTarget {
        assessed_at_us: 2 * P + 30,
        source_generation: 1,
        application_ordinal: Some(n),
    }
}
