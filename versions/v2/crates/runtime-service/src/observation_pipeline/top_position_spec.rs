//! New F3 runtime-boundary oracles. Pure memory, no workers or I/O.
use super::{
    family_state::initial_families,
    mapper,
    top_position_owner::TopPositionOwner,
    top_position_source::{self as source, *},
};
use std::sync::Arc;
use v2_market_data_binance::positioning::{
    TOP_TRADER_POSITION_PERIOD_US, TopTraderPositionRatioRequest as Request,
    TopTraderPositionRatioResponse as Response,
};
use v2_market_data_binance::{AdapterPairIdentity, FuturesMarketFamily};
use v2_market_observation::{
    ObservationFamily as F, ObservationPayload as P,
    positioning::top_position::quality::TopTraderPositionQualityKind as K,
};
use v2_runtime_core::SharedSettingsSnapshot;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.top_trader_position_ratio_sampler = true;
    SettingsPort::new().apply(c).unwrap()
}
fn request(s: &SharedSettingsSnapshot) -> Request {
    Request {
        market_family: FuturesMarketFamily::UsdM,
        symbol: AdapterPairIdentity::new("BTCUSDT").unwrap(),
        period_us: TOP_TRADER_POSITION_PERIOD_US,
        source_revision: s.revision(),
        source_fingerprint: s.fingerprint(),
        sampler_generation: 1,
        request_sequence: 1,
        access: v2_market_data_binance::positioning::TopTraderPositionAccess::Ready {
            rotation_generation: 7,
        },
    }
}
fn response(s: &SharedSettingsSnapshot) -> Response {
    Response::Reported(
        v2_market_data_binance::positioning::TopTraderPositionRatioSample {
            request: request(s),
            long_short_ratio: 4.0,
            long_position_fraction: 0.4,
            short_position_fraction: 0.6,
            period_end_us: 300_000_000,
            request_started_us: 300_000_010,
            received_at_us: 300_000_020,
        },
    )
}
#[test]
fn f3_provider_mapping_keeps_original_population_clocks_and_bits() {
    let s = settings();
    let o = source::mapping::response(response(&s), &s, 1, 300_000_030)
        .expect("missing F3 runtime mapping");
    assert_eq!(o.header.family, F::TopTraderPositionRatio);
    assert_eq!(o.header.sample.provider_sequence, 0);
    let P::TopTraderPositionRatioDetails(d) = o.payload else {
        panic!("wrong population")
    };
    assert_eq!(d.long_short_ratio.to_bits(), 4.0f64.to_bits());
    assert_eq!(d.long_position_fraction, 0.4);
    assert_eq!(
        (d.request_started_us, o.header.sample.receive_time_us),
        (300_000_010, 300_000_020)
    );
}
#[test]
fn f3_runtime_owner_updates_once_with_the_same_full_settings_allocation() {
    let s = settings();
    let o = source::mapping::response(response(&s), &s, 1, 300_000_030).expect("missing mapping");
    let item = mapper::direct_work_item(o, &s).expect("F3 direct admission missing");
    assert!(Arc::ptr_eq(&item.settings, &s));
    let mut owner = TopPositionOwner::new(&s);
    let mut families = initial_families(&s);
    assert!(
        owner
            .apply_and_record(&item, 300_000_030, &mut families)
            .is_some(),
        "runtime did not delegate F3"
    );
    let (raw, change) = owner.snapshot_pair(300_000_030).unwrap();
    assert_eq!(raw.reported_receipts, 1);
    assert!(change.series.value.is_none());
    assert_eq!(change.application_ordinal, Some(1));
    assert_eq!(raw.latest.unwrap().header, o.header);
}
#[test]
fn missing_credential_is_explicit_before_external_sampler_start() {
    use source::factory::{BinanceTopFactory, StartFailure, TopSamplerFactory};
    let s = settings();
    let custody = Arc::new(TopPositionCustody::new(s.clone(), 1).unwrap());
    assert!(matches!(
        BinanceTopFactory::default().start(&s, 1, custody),
        Err(StartFailure::MissingCredential)
    ));
}
#[test]
fn original_access_rejection_is_value_free_and_preserves_the_bound_request() {
    let s = settings();
    let req = request(&s);
    let n = CustodiedNotice {
        settings: s.clone(),
        request: req,
        outcome: CustodyOutcome::Failed(
            req,
            v2_market_data_binance::positioning::TopTraderPositionRequestFailure::AccessRejected {
                rotation_generation: 7,
            },
        ),
    };
    let o = source::mapping::notice(&n, 2, 300_000_040).expect("missing rejected-access mapping");
    let P::TopTraderPositionQuality(q) = o.payload else {
        panic!("access became provider data")
    };
    assert_eq!(q.kind, K::AccessRejected);
    assert_eq!(q.request_sequence, Some(1));
    assert!(q.request_started_us.is_none() && q.received_at_us.is_none());
    assert_eq!(o.header.sample.source.settings_revision, s.revision());
}
