//! Real service application proofs; not a transport or publication currency certificate.
use super::OpenInterestOwner;
use crate::observation_pipeline::{
    linked_recorder_supervisor::LinkedRecorderState, mapper::ObservationWorkItem,
};
use v2_market_observation::*;
mod fixture;
mod missing_time_spec;
use fixture::Fixture;

// Raw provider fixture fields belong to this explicit test boundary.
impl Fixture {
    pub fn parsed_mark(
        &self,
        event_ms: u64,
        receive_us: u64,
        index: bool,
        price: u64,
    ) -> ObservationWorkItem {
        let index = if index { ",\"i\":\"100\"" } else { "" };
        let payload =
            include_str!("../../../../../fixtures/binance/oi-mark-retirement.json.template")
                .trim_end_matches('\n')
                .replace("@EVENT_MS@", &event_ms.to_string())
                .replace("@MARK_PRICE@", &price.to_string())
                .replace("@INDEX_FIELD@", index);
        let event = v2_market_data_binance::parse_event_with_source(
            &payload,
            receive_us,
            self.settings.revision(),
            self.settings.fingerprint(),
        )
        .unwrap()
        .unwrap();
        crate::observation_pipeline::mapper::map_accepted_event(&event, &self.settings).unwrap()
    }
}

#[test]
fn retired_mark_cannot_replace_selected_input_or_valuation() {
    let mut f = Fixture::new();
    f.seed();
    let before = f.state();
    // Ingress already rejects this retired row; bypass it to test service defense.
    assert!(
        f.apply_direct(&f.item(true, 1, 11, 30, 900.0)),
        "an optional OI refusal cannot veto the shared pipeline"
    );
    let after = f.state();
    assert_eq!(after.domain, before.domain);
    assert_eq!(
        after
            .domain
            .snapshot
            .marked_quote_amount
            .value
            .map(f64::to_bits),
        Some(200.0f64.to_bits())
    );
}

#[test]
fn duplicate_mark_leaves_oi_unchanged_without_vetoing_shared_pipeline() {
    let mut f = Fixture::new();
    f.seed();
    let before = f.state();
    assert!(
        f.submit(f.item(true, 2, 10, 20, 100.0)),
        "optional consumer rejection preserves shared continuation"
    );
    assert_eq!(f.state().domain, before.domain);
}

#[test]
fn cross_provenance_does_not_compare_unrelated_sequence_representations() {
    let mut f = Fixture::new();
    f.seed();
    let mut input = f.item(true, 2, 9, 30, 900.0);
    input.observation.header.sample.source.provenance = IdentityProvenance::CompatibilityRoute;
    let identity = input.observation.header.sample;
    assert!(f.submit(input), "shared continuation remains independent");
    let snapshot = f.state().domain.snapshot;
    assert_eq!(snapshot.marked_quote_amount.value, Some(1800.0));
    assert_eq!(snapshot.marked_inputs.unwrap().mark, Some(identity));
}

#[test]
fn invalid_newer_mark_does_not_retire_a_valid_lane() {
    let mut f = Fixture::new();
    f.seed();
    let before = f.state();
    let mut bad = f.item(true, 3, 1, 30, 100.0);
    if let ObservationPayload::ReferencePrice { mark_price, .. } = &mut bad.observation.payload {
        *mark_price = f64::NAN;
    }
    // Deliberately bypass ingress numeric validation to pin the service's reducer outcome.
    assert!(
        f.apply_direct(&bad),
        "OI rejection cannot veto shared continuation"
    );
    assert_eq!(f.state().domain, before.domain);
    assert!(f.submit(f.item(true, 2, 11, 31, 110.0)));
    assert_eq!(
        f.state().domain.snapshot.marked_quote_amount.value,
        Some(220.0)
    );
}

#[test]
fn new_mark_generation_restarts_sequence_independently_of_oi() {
    let mut f = Fixture::new();
    f.seed();
    assert!(f.submit(f.item(true, 3, 1, 15, 110.0)));
    let snapshot = f.state().domain.snapshot;
    assert_eq!(snapshot.marked_quote_amount.value, Some(220.0));
    let inputs = snapshot.marked_inputs.unwrap();
    assert_eq!(inputs.current.source.source_generation, 1);
    assert_eq!(inputs.mark.unwrap().source.source_generation, 3);
}

#[test]
fn equal_settings_values_on_another_arc_cannot_mutate_mark_state() {
    let mut f = Fixture::new();
    f.seed();
    let before = f.state();
    let mut input = f.item(true, 3, 1, 30, 900.0);
    input.settings = std::sync::Arc::new((*input.settings).clone());
    assert!(
        f.apply_direct(&input),
        "OI rejection cannot veto shared continuation"
    );
    assert_eq!(f.state().domain, before.domain);
}

#[test]
fn wrong_header_settings_cannot_mutate_mark_state() {
    let mut f = Fixture::new();
    f.seed();
    let before = f.state();
    for field in 0..4 {
        let mut input = f.item(true, 3, 1, 30, 900.0);
        let source = &mut input.observation.header.sample.source;
        match field {
            0 => source.settings_revision += 1,
            1 => source.settings_fingerprint ^= 1,
            2 => source.pair = PairIdentity::new("ETHUSDT").unwrap(),
            _ => source.market_family = MarketFamily::Spot,
        }
        assert!(
            f.apply_direct(&input),
            "shared continuation component {field}"
        );
        assert_eq!(f.state().domain, before.domain);
    }
}

#[test]
fn cold_service_rejects_retired_mark_without_rewriting_legacy_state() {
    let mut f = Fixture::new();
    f.seed();
    let before = f.state();
    f.restore();
    assert_eq!(
        f.state(),
        before,
        "cold construction preserves exact raw state"
    );
    assert!(
        f.submit(f.item(true, 1, 11, 30, 900.0)),
        "stored mark is an OI retirement floor, not a shared veto"
    );
    assert_eq!(f.state().domain, before.domain);
    assert!(f.submit(f.item(true, 2, 11, 31, 110.0)));
    assert_eq!(
        f.state().domain.snapshot.marked_quote_amount.value,
        Some(220.0)
    );
}

#[test]
fn actual_parser_fallback_to_rich_mark_keeps_distinct_sequence_representations() {
    let mut f = Fixture::new();
    assert!(f.submit(f.item(false, 1, 1, 10, 2.0)));
    let fallback = f.parsed_mark(10, 10_001, false, 100);
    assert_eq!(fallback.observation.header.sample.provider_sequence, 10_000);
    assert!(f.submit(fallback));
    let rich = f.parsed_mark(11, 11_001, true, 110);
    let identity = rich.observation.header.sample;
    assert_eq!(identity.provider_sequence, 11);
    assert_eq!(identity.event_time_us, 11_000);
    assert!(f.submit(rich));
    let snapshot = f.state().domain.snapshot;
    assert_eq!(snapshot.marked_quote_amount.value, Some(220.0));
    assert_eq!(snapshot.marked_inputs.unwrap().mark, Some(identity));
}

#[test]
fn actual_parser_rich_to_fallback_mark_uses_canonical_event_order() {
    let mut f = Fixture::new();
    assert!(f.submit(f.item(false, 1, 1, 10, 2.0)));
    assert!(f.submit(f.parsed_mark(10, 10_001, true, 100)));
    let fallback = f.parsed_mark(11, 11_001, false, 110);
    let identity = fallback.observation.header.sample;
    assert_eq!(identity.provider_sequence, 11_000);
    assert_eq!(identity.event_time_us, 11_000);
    assert!(f.submit(fallback));
    let snapshot = f.state().domain.snapshot;
    assert_eq!(snapshot.marked_quote_amount.value, Some(220.0));
    assert_eq!(snapshot.marked_inputs.unwrap().mark, Some(identity));
}

#[test]
fn actual_parser_older_cross_provenance_mark_cannot_replace_a_newer_event() {
    let mut f = Fixture::new();
    assert!(f.submit(f.item(false, 1, 1, 10, 2.0)));
    assert!(f.submit(f.parsed_mark(11, 11_001, true, 100)));
    let before = f.state();
    // Later arrival and a numerically larger sequence do not make an older E current.
    assert!(f.submit(f.parsed_mark(10, 12_001, false, 900)));
    assert_eq!(f.state().domain, before.domain);
}
