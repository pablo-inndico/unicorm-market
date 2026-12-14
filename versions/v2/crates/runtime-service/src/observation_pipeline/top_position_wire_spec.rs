//! New pure publication/tp1 oracles. No workers, socket, filesystem or credential.
use super::{family_state::initial_families, top_position_owner::TopPositionOwner, *};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
const P: u64 = 300_000_000;
fn snapshot() -> (SharedSettingsSnapshot, ObservationSnapshot) {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .top_trader_position_ratio_sampler = true;
    let s = SettingsPort::new().apply(candidate).unwrap();
    let mut owner = TopPositionOwner::new(&s);
    let mut families = initial_families(&s);
    for (sequence, end, ratio) in [(1, P, 1.0), (2, 2 * P, 4.0)] {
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
        let d = positioning::top_position::TopTraderPositionRatioDetails {
            long_short_ratio: ratio,
            long_position_fraction: 0.4,
            short_position_fraction: 0.6,
            period_us: P,
            period_end_us: end,
            request_started_us: end + 1,
            request_sequence: sequence,
        };
        let input = Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                ObservationFamily::TopTraderPositionRatio,
                ProviderSampleIdentity::new(source, 0, end, end + 2).unwrap(),
                [],
            ),
            ObservationPayload::TopTraderPositionRatioDetails(d),
        );
        let item = mapper::direct_work_item(input, &s).unwrap();
        owner
            .apply_and_record(&item, end + 3, &mut families)
            .unwrap();
    }
    let mut top = super::top_position_status::from_owner(&owner, 2 * P + 30);
    let (i, _rx) = ingress::ObservationIngress::bounded(s.clone());
    super::top_position_status::apply(
        &mut top,
        &mut families[8],
        i.snapshot()
            .family(ObservationFamily::TopTraderPositionRatio)
            .unwrap(),
    );
    let mut out = ObservationSnapshot::empty(s.revision(), s.fingerprint(), 2 * P + 31);
    out.top_position = top;
    (s, out)
}
fn decoded(snapshot: &ObservationSnapshot, limit: usize) -> String {
    let encoded = status::encode_operator_appendix(snapshot, None, limit).unwrap();
    let hex = encoded.rsplit(':').next().unwrap();
    String::from_utf8(
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect(),
    )
    .unwrap()
}
#[test]
fn tp1_backend_publishes_supplied_values_formula_and_original_clocks() {
    let (_, out) = snapshot();
    let body = decoded(&out, 65536);
    let row = body
        .split(';')
        .find(|s| s.starts_with("tp1,"))
        .expect("missing backend tp1");
    let f = row.split(',').collect::<Vec<_>>();
    assert_eq!(f.len(), 56);
    assert_eq!(f[10], 4.0f64.to_bits().to_string());
    assert_eq!(f[27], 3.0f64.to_bits().to_string());
    assert_eq!(&f[28..32], ["8", "6", "ratio", "300000000"]);
    assert_eq!(f[15], (2 * P + 1).to_string());
    assert_eq!(f[16], (2 * P + 2).to_string());
}
#[test]
fn absent_or_over_budget_tp1_keeps_the_exact_old_empty_appendix() {
    let (_, mut out) = snapshot();
    let expected = format!(
        "1,{},{},{},{}",
        out.schema_version, out.settings_revision, out.settings_fingerprint, out.published_at_us
    );
    assert_eq!(decoded(&out, expected.len()), expected);
    out.top_position = None;
    assert_eq!(decoded(&out, 65536), expected);
}
#[test]
fn access_blocking_has_priority_over_a_higher_ingress_generation() {
    let (_, mut out) = snapshot();
    let top = out.top_position.as_mut().unwrap();
    top.access_blocked = true;
    let mut family = initial_families(
        &SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap(),
    )
    .remove(8);
    let mut input = *ingress::ObservationIngress::bounded(
        SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap(),
    )
    .0
    .snapshot()
    .family(ObservationFamily::TopTraderPositionRatio)
    .unwrap();
    input.generation = 2;
    input.authoritative = true;
    super::top_position_status::apply(&mut out.top_position, &mut family, &input);
    let p = out.top_position.unwrap();
    assert_eq!(
        p.raw.availability,
        ObservationAvailability::Unavailable,
        "access refusal cannot become mere ingress warmup"
    );
    assert!(p.change.series.value.is_none());
    assert!(
        p.change
            .limitations
            .contains(LimitationCode::CredentialUnavailable)
    );
    assert!(
        p.change
            .limitations
            .contains(LimitationCode::SourceUnavailable)
    );
}
#[test]
fn publication_without_its_family_cannot_expose_unobserved_f3_authority() {
    let (s, out) = snapshot();
    let cache = status::ObservationCache::new();
    let (i, _rx) = ingress::ObservationIngress::bounded(s.clone());
    assert!(status::publish_snapshot(
        &cache,
        &i,
        None,
        linked_recorder_supervisor::LinkedRecorderState::RecordingDisabled,
        &s,
        status::ObservationSnapshotState {
            public_trades: None,
            reference_point_witness: None,
            oi_point_witness: None,
            reference_witness: None,
            rpi_fact: None,
            top_position: out.top_position,
            top_account: None,
            families: &[],
            metrics: &[],
            reference: None,
            open_interest: None,
            liquidation: None,
            global_account: None,
            global_account_change: None
        }
    ));
    assert!(
        cache.try_snapshot().unwrap().top_position.is_none(),
        "unobserved default gate escaped publication"
    );
}
