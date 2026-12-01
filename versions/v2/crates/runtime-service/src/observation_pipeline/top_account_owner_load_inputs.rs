//! Synthetic normalized F2 provider inputs, never source or credential I/O.
use v2_market_observation::{
    DataClass, IdentityProvenance, MarketFamily, Observation, ObservationFamily, ObservationHeader,
    ObservationPayload, PairIdentity, ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
    positioning::top_account::{
        TopTraderAccountRatioDetails,
        quality::{
            TopTraderAccountQuality, TopTraderAccountQualityKind as K,
            TopTraderAccountSamplerTelemetry,
        },
    },
};
use v2_runtime_core::SharedSettingsSnapshot;
pub(super) fn observation(
    s: &SharedSettingsSnapshot,
    quality: bool,
) -> v2_market_observation::TypedObservation {
    let now = crate::now_us() - 1_000;
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderAccountRatio,
        if quality {
            IdentityProvenance::RouteConfigured
        } else {
            IdentityProvenance::PayloadVerified
        },
        1,
        s.revision(),
        s.fingerprint(),
    );
    let q = TopTraderAccountQuality {
        assessment_sequence: 1,
        assessed_at_us: now,
        kind: K::Healthy,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: Some(TopTraderAccountSamplerTelemetry {
            last_request_sequence: 1,
            requests: 1,
            rate_limits: 0,
            queue_capacity: 32,
            queue_depth: 0,
            queue_high_water: 1,
            dropped_outputs: 0,
            backoff_us: 0,
        }),
    };
    let header = ObservationHeader::new(
        if quality {
            DataClass::QualityMetadata
        } else {
            DataClass::ProviderAggregateSample
        },
        ObservationFamily::TopTraderAccountRatio,
        ProviderSampleIdentity::new(source, 0, now, now).unwrap(),
        if quality {
            q.limitations()
        } else {
            Default::default()
        }
        .iter(),
    );
    Observation::new(
        header,
        if quality {
            ObservationPayload::TopTraderAccountQuality(q)
        } else {
            ObservationPayload::TopTraderAccountRatioDetails(TopTraderAccountRatioDetails {
                long_short_ratio: 2.0,
                long_account_fraction: 0.6,
                short_account_fraction: 0.3,
                period_us: 300_000_000,
                period_end_us: now,
                request_started_us: now - 1,
                request_sequence: 1,
            })
        },
    )
}
