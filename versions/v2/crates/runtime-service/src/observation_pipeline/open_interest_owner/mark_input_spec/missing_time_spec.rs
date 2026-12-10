//! Retirement order is canonical time, not provider sequence representation.
use super::{Fixture, OpenInterestOwner};
use crate::observation_pipeline::mapper::ObservationWorkItem;
use v2_market_observation::{IdentityProvenance, OpenInterestApplyOutcome};

impl Fixture {
    fn optional_time_mark(
        &self,
        event_ms: Option<u64>,
        receive_us: u64,
        price: u64,
    ) -> ObservationWorkItem {
        let event_field = event_ms.map_or_else(String::new, |v| format!("\"E\":{v},"));
        let payload =
            include_str!("../../../../../../fixtures/binance/oi-mark-retirement.json.template")
                .trim_end_matches('\n')
                .replace("\"E\":@EVENT_MS@,", &event_field)
                .replace("@MARK_PRICE@", &price.to_string())
                .replace("@INDEX_FIELD@", ",\"i\":\"100\"");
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
    fn missing_time_seed(&mut self) {
        assert!(self.submit(self.item(false, 1, 1, 10, 2.0)));
        assert!(self.submit(self.optional_time_mark(None, 10_001, 100)));
        assert_eq!(
            self.state().domain.snapshot.marked_quote_amount.value,
            Some(200.0)
        );
    }
    fn assert_selected(&self, item: &ObservationWorkItem, amount: f64) {
        let snapshot = self.state().domain.snapshot;
        assert_eq!(
            snapshot.marked_quote_amount.value.map(f64::to_bits),
            Some(amount.to_bits())
        );
        assert_eq!(
            snapshot.marked_inputs.unwrap().mark,
            Some(item.observation.header.sample)
        );
    }
}

#[test]
fn populated_time_after_missing_time_reaches_service_without_rewriting_ids() {
    let mut f = Fixture::new();
    f.missing_time_seed();
    let previous = f.state().domain.selected_mark.unwrap().0;
    let next = f.optional_time_mark(Some(11), 11_001, 110);
    let sample = next.observation.header.sample;
    assert_eq!(previous.provider_sequence, 10_001);
    assert_eq!(sample.provider_sequence, 11);
    assert_eq!(sample.event_time_us, 11_000);
    assert_eq!(
        sample.source.provenance,
        IdentityProvenance::CompatibilityRoute
    );
    assert_eq!(sample.source, previous.source);
    assert!(f.submit(next.clone()));
    f.assert_selected(&next, 220.0);
}

#[test]
fn populated_time_after_missing_time_reaches_pure_reducer() {
    let mut f = Fixture::new();
    f.missing_time_seed();
    let next = f.optional_time_mark(Some(11), 11_001, 110);
    assert_eq!(
        f.owner.reducer.apply(next.observation, 11_001),
        OpenInterestApplyOutcome::Applied
    );
    let snapshot = f.owner.reducer.snapshot();
    assert_eq!(
        snapshot.marked_quote_amount.value.map(f64::to_bits),
        Some(220.0f64.to_bits())
    );
    assert_eq!(
        snapshot.marked_inputs.unwrap().mark,
        Some(next.observation.header.sample)
    );
}

#[test]
fn higher_opaque_sequence_cannot_replace_newer_canonical_service_mark() {
    let mut f = Fixture::new();
    f.seed();
    let before = f.state().domain;
    let mut older = f.item(true, 2, 11, 30, 900.0);
    older.observation.header.sample.event_time_us = 19;
    assert!(f.submit(older));
    assert_eq!(f.state().domain, before);
}

#[test]
fn higher_opaque_sequence_cannot_replace_newer_canonical_pure_mark() {
    let mut f = Fixture::new();
    f.seed();
    let before = f.state().domain;
    let mut older = f.item(true, 2, 11, 30, 900.0);
    older.observation.header.sample.event_time_us = 19;
    assert_eq!(
        f.owner.reducer.apply(older.observation, 30),
        OpenInterestApplyOutcome::RejectedOrder
    );
    assert_eq!(f.state().domain, before);
}

#[test]
fn cold_floor_keeps_raw_identity_and_accepts_newer_populated_time() {
    let mut f = Fixture::new();
    f.missing_time_seed();
    let before = f.state();
    let cut = before.assessed_at_us;
    let live = super::super::continuation::rebind::OpenInterestRebind {
        current_status: f.owner.current_status.clone(),
        history_supervisor: f.owner.history_supervisor.clone(),
        audit: f.owner.audit.clone(),
        clock: 0.into(),
    };
    f.owner = OpenInterestOwner::try_from((before.clone(), &f.settings, cut, live)).unwrap();
    assert_eq!(f.state(), before);
    let next = f.optional_time_mark(Some(11), 11_001, 110);
    assert!(f.submit(next.clone()));
    f.assert_selected(&next, 220.0);
}

#[test]
fn missing_time_after_populated_time_uses_unchanged_receive_fallback() {
    let mut f = Fixture::new();
    assert!(f.submit(f.item(false, 1, 1, 10, 2.0)));
    assert!(f.submit(f.optional_time_mark(Some(10), 10_001, 100)));
    let next = f.optional_time_mark(None, 11_001, 110);
    let sample = next.observation.header.sample;
    assert_eq!(sample.provider_sequence, 11_001);
    assert_eq!(sample.event_time_us, sample.receive_time_us);
    assert!(f.submit(next.clone()));
    f.assert_selected(&next, 220.0);
}

#[test]
fn equal_provider_time_with_later_arrival_cannot_change_selected_mark() {
    let mut f = Fixture::new();
    assert!(f.submit(f.item(false, 1, 1, 10, 2.0)));
    assert!(f.submit(f.optional_time_mark(Some(10), 10_001, 100)));
    let before = f.state().domain;
    let next = f.optional_time_mark(Some(10), 11_001, 900);
    assert!(f.submit(next.clone()));
    assert_eq!(f.state().domain, before);
    assert_eq!(
        f.owner.reducer.apply(next.observation, 11_001),
        OpenInterestApplyOutcome::RejectedOrder
    );
    assert_eq!(f.state().domain, before);
}

#[test]
fn new_generation_still_allows_mark_clock_reset_independently_of_oi() {
    let mut f = Fixture::new();
    f.missing_time_seed();
    let mut next = f.optional_time_mark(Some(1), 1_001, 110);
    next.observation.header.sample.source.source_generation = 2;
    assert!(f.submit(next.clone()));
    f.assert_selected(&next, 220.0);
    assert_eq!(
        f.state()
            .domain
            .snapshot
            .current
            .unwrap()
            .identity
            .source
            .source_generation,
        1
    );
}
