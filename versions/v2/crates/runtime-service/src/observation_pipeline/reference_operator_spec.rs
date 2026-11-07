use v2_market_observation::{
    DataClass, FamilyCoverage, IdentityProvenance, MarketFamily, Observation,
    ObservationAvailability, ObservationFamily, ObservationHeader, ObservationPayload,
    PairIdentity, ProviderSampleIdentity, ReferenceSourceQuality, SampledSourceReason,
    SampledSourceState, SourceIdentity, SourceRoute, TradeSide, VenueId,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

use super::{family_state::initial_families, reference_operator, reference_owner::ReferenceOwner};

#[test]
fn reference_operator_section_is_complete_typed_and_exact_pass_through() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.reference_price_bridge = true;
    candidate.observation_policy.funding_policy_sampler_enabled = true;
    candidate.observation_policy.provider_basis_sampler_enabled = true;
    let settings = port.apply(candidate).expect("valid settings");
    let mut owner = ReferenceOwner::new(&settings).expect("reference owner");

    let spot = Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            identity(
                &settings,
                MarketFamily::Spot,
                SourceRoute::SpotPublicTrade,
                11,
                900,
            ),
            [v2_market_observation::LimitationCode::ProviderAggregatedExecution],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 101.25,
            total_quantity: 2.5,
        },
    );
    owner.apply(spot, 950).expect("spot accepted");
    let reference = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::ReferencePrice,
            identity(
                &settings,
                MarketFamily::UsdM,
                SourceRoute::MarkPrice,
                12,
                920,
            ),
            [],
        ),
        ObservationPayload::ReferencePrice {
            mark_price: 102.5,
            index_price: Some(102.0),
            estimated_settle_price: None,
            funding_rate: Some(0.0001),
            next_funding_time_us: Some(3_600_000_000),
        },
    );
    owner.apply(reference, 970).expect("reference accepted");
    let quality_identity = identity(
        &settings,
        MarketFamily::UsdM,
        SourceRoute::FundingPolicy,
        13,
        930,
    );
    let quality = ReferenceSourceQuality {
        family: ObservationFamily::FundingPolicy,
        identity: quality_identity,
        state: SampledSourceState::RateLimited,
        reason: SampledSourceReason::RateLimited,
        requests: 7,
        provider_weight: 42,
        rate_limits: 3,
        queue_depth: 1,
        queue_high_water: 4,
        dropped_outputs: 0,
        backoff_us: 500_000,
        limitations: SampledSourceReason::RateLimited.limitations(),
    };
    owner
        .apply(
            Observation::new(
                ObservationHeader::new(
                    DataClass::QualityMetadata,
                    ObservationFamily::FundingPolicy,
                    quality_identity,
                    quality.limitations.iter(),
                ),
                ObservationPayload::ReferenceSourceQuality(quality),
            ),
            980,
        )
        .expect("quality accepted");

    let snapshot = owner.snapshot().expect("reference snapshot");
    let mut families = initial_families(&settings);
    let trade_family = &mut families[usize::from(ObservationFamily::ExecutedTrade.code() - 1)];
    trade_family.availability = ObservationAvailability::Authoritative;
    trade_family.coverage = Some(FamilyCoverage {
        retained_samples: 7,
        complete_samples: 5,
    });
    trade_family.telemetry.observed_cadence_us = Some(1_234);
    trade_family.telemetry.freshness_us = 50;

    let mut payload = "1,1,1,1,1000".to_owned();
    reference_operator::append_section(&mut payload, &snapshot, &families)
        .expect("bounded reference section");
    let nested = decode_nested(payload.rsplit(';').next().expect("reference section"));

    assert!(nested.starts_with(&format!(
        "1,{},{},{};",
        settings.revision(),
        settings.fingerprint(),
        snapshot.published_at_us
    )));
    assert_eq!(nested.matches(";d,").count(), 2);
    assert_eq!(nested.matches(";p,").count(), 6);
    assert_eq!(nested.matches(";m,").count(), 3);
    assert_eq!(nested.matches(";q,").count(), 2);
    assert!(
        nested.contains(&format!(",{},", 101.25_f64.to_bits())),
        "missing exact spot price bits in {nested}"
    );
    assert!(
        nested.contains(&format!(",{},", 0.0001_f64.to_bits())),
        "missing exact funding bits in {nested}"
    );
    assert!(
        nested.contains(",1234,"),
        "runtime cadence must pass through"
    );
    let direct = nested
        .split(';')
        .find(|row| row.starts_with("d,1,"))
        .expect("spot direct row")
        .split(',')
        .collect::<Vec<_>>();
    assert_eq!(&direct[9..14], ["1234", "2", "1", "7", "5"]);
    assert!(nested.contains(",1,1,BTCUSDT,2,2,3,11,900,900"));
    assert!(
        nested.contains(";q,11,1,4,1,4,8,7,42,3,1,4,0,500000,50,5,1,2,BTCUSDT,9,2,3,13,930,930")
    );
    assert!(nested.contains(";q,12,1,4,0,0,0,0,0,0,0,0,0,0,0,-,0,0,-,0,0,0,0,0,0"));
}

fn identity(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    family: MarketFamily,
    route: SourceRoute,
    sequence: u64,
    time_us: u64,
) -> ProviderSampleIdentity {
    ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            family,
            PairIdentity::new("BTCUSDT").unwrap(),
            route,
            IdentityProvenance::PayloadVerified,
            3,
            settings.revision(),
            settings.fingerprint(),
        ),
        sequence,
        time_us,
        time_us,
    )
    .unwrap()
}

fn decode_nested(section: &str) -> String {
    let mut parts = section.split(',');
    assert_eq!(parts.next(), Some("ref1"));
    let length = parts.next().unwrap().parse::<usize>().unwrap();
    let hexadecimal = parts.next().unwrap();
    assert!(parts.next().is_none());
    let bytes = hexadecimal
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(bytes.len(), length);
    String::from_utf8(bytes).unwrap()
}
