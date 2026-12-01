use super::{fixture::Fixture, *};
use v2_market_observation::*;
#[test]
fn selected_metrics_recompute_at_owner_clock_with_later_record_availability() {
    let f = Fixture::new();
    let result = f.run();
    let r = f.observed.reference.unwrap();
    let oi = f.observed.open_interest.unwrap();
    for (actual, expected) in [
        (result.basis, r.spot_perpetual_basis.metric),
        (result.premium, r.mark_index_premium.metric),
        (result.oi_relative, oi.relative_change),
        (result.oi_marked, oi.marked_quote_amount),
        (result.rpi_quantity, f.observed.metrics[0]),
        (result.rpi_share, f.observed.metrics[1]),
    ] {
        assert_eq!(actual, O::ConditionalPublication(expected));
    }
    assert_eq!(oi.marked_inputs.unwrap().mark.unwrap().receive_time_us, 480);
    assert_eq!(oi.current.unwrap().identity.receive_time_us, 400);
}
#[test]
fn missing_qualification_never_defaults_to_healthy() {
    let mut f = Fixture::new();
    f.observed.publication_qualification = None;
    assert_eq!(
        f.run().premium,
        O::RecordedOnly(L::MissingPublicationContext)
    );
}
#[test]
fn a_missing_terminal_mark_does_not_erase_relative_oi_evidence() {
    let mut f = Fixture::new();
    f.data_mut(ObservationFamily::ReferencePrice).records.pop();
    let result = f.run();
    assert!(matches!(result.oi_marked, O::RecordedOnly(_)));
    assert_eq!(
        result.oi_relative,
        O::ConditionalPublication(f.observed.open_interest.unwrap().relative_change)
    );
}
#[test]
fn finite_saved_total_is_never_used_as_recomputed_value() {
    let mut f = Fixture::new();
    f.observed
        .open_interest
        .as_mut()
        .unwrap()
        .marked_quote_amount
        .value = Some(999.0);
    assert!(matches!(f.run().oi_marked, O::Diverged(_)));
}
#[test]
fn a_stale_rpi_publication_keeps_the_cached_owner_clock() {
    let mut f = Fixture::new();
    let gate = f
        .observed
        .publication_qualification
        .as_mut()
        .unwrap()
        .executed_trade
        .as_mut()
        .unwrap();
    gate.owner_stale = [true; 2];
    for m in &mut f.observed.metrics {
        m.availability = ObservationAvailability::Stale;
        m.limitations.insert(LimitationCode::StaleInput);
    }
    assert_eq!(
        f.run().rpi_quantity,
        O::ConditionalPublication(f.observed.metrics[0])
    );
    assert_eq!(f.observed.metrics[0].observed_at_us, 200);
}
