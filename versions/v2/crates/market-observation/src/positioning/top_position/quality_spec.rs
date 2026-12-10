use super::*;
use crate::positioning::top_position::{TopTraderPositionInput, TopTraderPositionObservation};
use crate::{PairIdentity, ProviderSampleIdentity, SourceIdentity};
use TopTraderPositionQualityKind as K;
pub(super) fn quality(kind: K) -> TopTraderPositionQuality {
    TopTraderPositionQuality {
        assessment_sequence: 2,
        assessed_at_us: 3_000_000,
        kind,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: None,
    }
}
fn receipt() -> TopTraderPositionQuality {
    TopTraderPositionQuality {
        request_sequence: Some(7),
        request_started_us: Some(1_000_000),
        received_at_us: Some(2_000_000),
        ..quality(K::ProviderNotReported)
    }
}
pub(super) fn telemetry() -> TopTraderPositionSamplerTelemetry {
    TopTraderPositionSamplerTelemetry {
        last_request_sequence: 35,
        requests: 35,
        rate_limits: 1,
        queue_capacity: 32,
        queue_depth: 2,
        queue_high_water: 32,
        dropped_outputs: 1,
        backoff_us: 60_000_000,
    }
}
fn header(q: &TopTraderPositionQuality) -> ObservationHeader {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::RouteConfigured,
        3,
        7,
        0,
    );
    ObservationHeader::new(
        DataClass::QualityMetadata,
        ObservationFamily::TopTraderPositionRatio,
        ProviderSampleIdentity::new(source, 0, q.assessed_at_us, q.assessed_at_us).unwrap(),
        q.limitations().iter(),
    )
}
#[test]
fn empty_response_is_a_clocked_quality_receipt_with_no_market_payload() {
    let q = receipt();
    assert!(q.is_valid());
    assert!(q.matches_header(&header(&q)));
    let payload = TopTraderPositionInput::Quality(q);
    assert_eq!(payload.data_class(), DataClass::QualityMetadata);
    assert_eq!(payload.family(), ObservationFamily::TopTraderPositionRatio);
    assert_eq!(
        q.limitations(),
        LimitationSet::from_codes([L::ProviderNotReported])
    );
    for case in 0..7 {
        let mut invalid = q;
        match case {
            0 => invalid.request_sequence = None,
            1 => invalid.request_sequence = Some(0),
            2 => invalid.request_started_us = None,
            3 => invalid.received_at_us = Some(999_999),
            4 => invalid.assessed_at_us = 1_999_999,
            5 => invalid.period_end_us = Some(1),
            _ => invalid.unknown_lineage_overflows = 1,
        }
        assert!(!invalid.is_valid(), "invalid receipt case{case}");
    }
}
#[test]
fn bound_failures_never_manufacture_original_transport_clocks() {
    for kind in [
        K::Cancelled,
        K::Dns,
        K::Timeout,
        K::Transport,
        K::Protocol,
        K::RateLimited,
        K::Oversized,
        K::Parse,
    ] {
        let q = TopTraderPositionQuality {
            request_sequence: Some(7),
            ..quality(kind)
        };
        assert!(q.is_valid(), "{kind:?}");
        assert!(q.matches_header(&header(&q)));
        for case in 0..6 {
            let mut invalid = q;
            match case {
                0 => invalid.request_sequence = None,
                1 => invalid.request_started_us = Some(1),
                2 => invalid.received_at_us = Some(2),
                3 => invalid.period_end_us = Some(1),
                4 => invalid.telemetry = Some(telemetry()),
                _ => invalid.sampler_reason = Some(SampledSourceReason::Timeout),
            }
            assert!(!invalid.is_valid(), "{kind:?} case{case}");
        }
    }
}
#[test]
fn refused_reported_or_empty_outputs_keep_real_clocks_without_market_values() {
    for kind in [
        K::OutputSaturated,
        K::OutputDisconnected,
        K::AccountingUnavailable,
        K::ShutdownRetired,
    ] {
        for period in [None, Some(1_500_000)] {
            let q = TopTraderPositionQuality {
                kind,
                period_end_us: period,
                ..receipt()
            };
            assert!(q.is_valid());
            assert!(q.limitations().contains(L::AdmissionLoss));
            let mut invalid = q;
            invalid.received_at_us = None;
            assert!(!invalid.is_valid());
            invalid = q;
            invalid.period_end_us = Some(2_000_001);
            assert!(!invalid.is_valid());
            invalid = q;
            invalid.request_started_us = Some(0);
            assert!(!invalid.is_valid());
        }
    }
}
#[test]
fn unbound_assessments_preserve_real_backoff_and_zero_scheduling_transitions() {
    for (kind, reason) in [
        (K::SamplerRateLimited, SampledSourceReason::RateLimited),
        (K::SamplerSaturated, SampledSourceReason::OutputSaturated),
        (K::SamplerUnavailable, SampledSourceReason::Timeout),
    ] {
        let q = TopTraderPositionQuality {
            sampler_reason: Some(reason),
            telemetry: Some(telemetry()),
            ..quality(kind)
        };
        assert!(q.is_valid());
        assert!(q.matches_header(&header(&q)));
        let mut transition = q;
        transition.telemetry.as_mut().unwrap().backoff_us = 0;
        assert!(transition.is_valid());
        for case in 0..9 {
            let mut invalid = q;
            match case {
                0 => invalid.request_sequence = Some(7),
                1 => invalid.telemetry = None,
                2 => invalid.sampler_reason = None,
                3 => invalid.sampler_reason = Some(SampledSourceReason::None),
                4 => {
                    invalid.telemetry.as_mut().unwrap().queue_depth =
                        invalid.telemetry.unwrap().queue_high_water + 1
                }
                5 => invalid.telemetry.as_mut().unwrap().queue_high_water = 33,
                6 => invalid.telemetry.as_mut().unwrap().rate_limits = 8,
                7 => invalid.telemetry.as_mut().unwrap().dropped_outputs = 8,
                _ => invalid.received_at_us = Some(1),
            }
            assert!(!invalid.is_valid(), "{kind:?} case{case}");
        }
    }
    let q = TopTraderPositionQuality {
        sampler_reason: Some(SampledSourceReason::RateLimited),
        telemetry: Some(telemetry()),
        ..quality(K::SamplerUnavailable)
    };
    assert!(
        !q.is_valid(),
        "unavailable may not absorb a rate-limited state"
    );
}
#[test]
fn lifecycle_and_unknown_lineage_have_canonical_absence_and_no_false_healthy_state() {
    for kind in [
        K::PolicyUpgradeRequired,
        K::Starting,
        K::Stopped,
        K::StartFailed,
        K::RuntimeStartFailed,
        K::WorkerDisconnected,
    ] {
        let q = quality(kind);
        assert!(q.is_valid(), "{kind:?}");
        let mut invalid = q;
        invalid.request_sequence = Some(1);
        assert!(!invalid.is_valid());
        invalid = q;
        invalid.unknown_lineage_overflows = 1;
        assert!(!invalid.is_valid());
    }
    assert!(!quality(K::Healthy).is_valid());
    let mut healthy = TopTraderPositionQuality {
        telemetry: Some(telemetry()),
        ..quality(K::Healthy)
    };
    assert!(!healthy.is_valid(), "backoff cannot be healthy");
    healthy.telemetry.as_mut().unwrap().backoff_us = 0;
    assert!(healthy.is_valid());
    for known_request in [None, Some(7)] {
        let q = TopTraderPositionQuality {
            request_sequence: known_request,
            unknown_lineage_overflows: u64::MAX,
            ..quality(K::UnknownLineage)
        };
        assert!(q.is_valid());
        let mut invalid = q;
        invalid.unknown_lineage_overflows = 0;
        assert!(!invalid.is_valid());
        invalid = q;
        invalid.received_at_us = Some(1);
        assert!(!invalid.is_valid());
    }
}

#[test]
fn strict_header_codes_and_envelope_layout_preserve_the_existing_contract() {
    let q = receipt();
    let valid = header(&q);
    for case in 0..13 {
        let mut h = valid;
        match case {
            0 => h.schema_version += 1,
            1 => h.data_class = DataClass::ProviderAggregateSample,
            2 => h.family = ObservationFamily::GlobalAccountRatio,
            3 => h.sample.source.route = SourceRoute::TopTraderAccountRatio,
            4 => h.sample.source.market_family = MarketFamily::Spot,
            5 => h.sample.source.provenance = IdentityProvenance::PayloadVerified,
            6 => h.sample.source.source_generation = 0,
            7 => h.sample.source.settings_revision = 0,
            8 => h.sample.provider_sequence = 7,
            9 => h.sample.event_time_us -= 1,
            11 => h.family = ObservationFamily::TopTraderAccountRatio,
            12 => h.sample.source.route = SourceRoute::GlobalAccountRatio,
            _ => h.limitations = LimitationSet::default(),
        }
        assert!(!q.matches_header(&h), "header case{case}");
    }
    for (i, kind) in K::ALL.into_iter().enumerate() {
        assert_eq!(kind.code(), (i + 1) as u8);
        assert_eq!(K::from_code(kind.code()), Ok(kind));
    }
    for code in [0, 27, 255] {
        assert!(K::from_code(code).is_err());
    }
    assert!(std::mem::size_of::<TopTraderPositionInput>() <= 280);
    assert!(std::mem::size_of::<TopTraderPositionObservation>() <= 376);
}
