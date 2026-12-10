use super::*;
use crate::*;

fn value() -> TopTraderPositionRatioDetails {
    TopTraderPositionRatioDetails {
        long_short_ratio: 2.5,
        long_position_fraction: 0.2,
        short_position_fraction: 0.4,
        period_us: TOP_TRADER_POSITION_PERIOD_US,
        period_end_us: 1_000_000,
        request_started_us: 2_000_000,
        request_sequence: 7,
    }
}
fn header() -> ObservationHeader {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::PayloadVerified,
        3,
        7,
        0,
    );
    ObservationHeader::new(
        DataClass::ProviderAggregateSample,
        ObservationFamily::TopTraderPositionRatio,
        ProviderSampleIdentity::new(source, 0, 1_000_000, 3_000_000).unwrap(),
        [],
    )
}

#[test]
fn independent_reported_values_and_real_zero_are_valid_without_reconstruction() {
    let mut sample = value();
    assert!(sample.is_valid());
    assert!(sample.matches_header(&header()));
    assert_eq!(
        (
            sample.long_short_ratio,
            sample.long_position_fraction,
            sample.short_position_fraction
        ),
        (2.5, 0.2, 0.4)
    );
    sample.long_short_ratio = 0.0;
    assert!(sample.is_valid());
    sample.long_short_ratio = f64::MAX;
    assert!(sample.is_valid());
}

#[test]
fn invalid_numbers_periods_and_local_identity_are_refused() {
    for bad in [f64::NAN, f64::INFINITY, -1.0] {
        let mut v = value();
        v.long_short_ratio = bad;
        assert!(!v.is_valid());
    }
    for bad in [f64::NAN, f64::INFINITY, -0.1, 1.1] {
        let mut v = value();
        v.long_position_fraction = bad;
        assert!(!v.is_valid());
        let mut v = value();
        v.short_position_fraction = bad;
        assert!(!v.is_valid());
    }
    let mut cases = [value(); 4];
    cases[0].period_us += 1;
    cases[1].period_end_us = 0;
    cases[2].request_started_us = 0;
    cases[3].request_sequence = 0;
    for v in cases {
        assert!(!v.is_valid());
    }
}

#[test]
fn exact_header_binding_refuses_foreign_population_route_provenance_and_native_sequence() {
    assert!(value().matches_header(&header()));
    let mut cases = [header(); 12];
    cases[0].schema_version += 1;
    cases[1].data_class = DataClass::DirectMarketEvent;
    cases[2].family = ObservationFamily::GlobalAccountRatio;
    cases[3].sample.source.market_family = MarketFamily::Spot;
    cases[4].sample.source.route = SourceRoute::TopTraderAccountRatio;
    cases[5].sample.source.provenance = IdentityProvenance::RouteConfigured;
    cases[6].sample.source.source_generation = 0;
    cases[7].sample.source.settings_revision = 0;
    cases[8].sample.provider_sequence = 7;
    cases[9].sample.event_time_us += 1;
    cases[10].sample.receive_time_us = 999_999;
    cases[11]
        .limitations
        .insert(LimitationCode::PayloadIdentityMissing);
    for h in cases {
        assert!(!value().matches_header(&h), "{h:?}");
    }
}

#[test]
fn provider_end_and_request_start_remain_independent_causal_clocks() {
    assert!(value().matches_header(&header())); // Older provider period is retained.
    let mut v = value();
    let mut h = header();
    v.period_end_us = 2_500_000;
    h.sample.event_time_us = v.period_end_us;
    assert!(v.matches_header(&h)); // Period may close while request is in flight.
    v.request_started_us = 3_000_001;
    assert!(!v.matches_header(&h));
    v = value();
    v.period_end_us = 3_000_001;
    h.sample.event_time_us = v.period_end_us;
    assert!(!v.matches_header(&h));
}

#[test]
fn matching_timestamps_never_allow_global_or_account_population_headers() {
    for family in [
        ObservationFamily::GlobalAccountRatio,
        ObservationFamily::TopTraderAccountRatio,
    ] {
        for route in [
            SourceRoute::GlobalAccountRatio,
            SourceRoute::TopTraderAccountRatio,
        ] {
            let mut h = header();
            h.family = family;
            h.sample.source.route = route;
            assert!(!value().matches_header(&h));
        }
    }
    assert!(value().matches_header(&header()));
}
