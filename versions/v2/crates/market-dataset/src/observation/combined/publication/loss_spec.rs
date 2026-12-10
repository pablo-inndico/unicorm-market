use super::{fixture::Fixture, *};
use crate::observation::{
    ObservationLossCause as Cause, ObservationLossLineage, ObservationLossSource,
    RecordedInputKind as K,
};
use v2_market_observation::*;
fn loss(f: &mut Fixture, family: ObservationFamily) -> ObservationLossLineage {
    let row = f.inputs.capture(family).records.last().unwrap();
    let mut loss = ObservationLossLineage::from_observation(row.observation, Cause::IngressFull);
    loss.receive_time_us = 900;
    loss.event_time_us = 900;
    loss.provider_sequence = 99;
    loss
}
fn veto(m: &mut MetricSnapshot) {
    m.value = None;
    m.availability = ObservationAvailability::Partial;
    m.limitations.insert(LimitationCode::AdmissionLoss);
}
#[test]
fn unrelated_scoped_losses_leave_all_selected_metrics_verifiable() {
    for mode in 0..5 {
        let mut f = Fixture::new();
        let mut l = loss(&mut f, ObservationFamily::ExecutedTrade);
        let scope = l.source_scope.as_mut().unwrap();
        match mode {
            0 => scope.source.market_family = MarketFamily::CoinM,
            1 => {
                scope.source.source_generation -= 1;
                l.source_generation -= 1;
            }
            2 => scope.source.pair = PairIdentity::new("ETHUSDT").unwrap(),
            3 => scope.source.provenance = IdentityProvenance::CompatibilityRoute,
            _ => l.cause_code = Cause::RecorderSaturated as u16,
        }
        f.data_mut(ObservationFamily::ExecutedTrade).losses.push(l);
        let r = f.run();
        assert!(
            matches!(r.basis, O::ConditionalPublication(_)),
            "mode{mode}: {:?}",
            r.basis
        );
        assert!(matches!(r.rpi_quantity, O::ConditionalPublication(_)));
        assert!(matches!(r.oi_marked, O::ConditionalPublication(_)));
    }
}
#[test]
fn mark_loss_degrades_premium_and_marked_oi_but_not_relative_oi_or_trades() {
    let mut f = Fixture::new();
    let l = loss(&mut f, ObservationFamily::ReferencePrice);
    f.data_mut(ObservationFamily::ReferencePrice).losses.push(l);
    let q = f.observed.publication_qualification.as_mut().unwrap();
    q.reference.as_mut().unwrap().premium_current = false;
    q.open_interest.as_mut().unwrap().marked_current = false;
    veto(
        &mut f
            .observed
            .reference
            .as_mut()
            .unwrap()
            .mark_index_premium
            .metric,
    );
    veto(
        &mut f
            .observed
            .open_interest
            .as_mut()
            .unwrap()
            .marked_quote_amount,
    );
    let r = f.run();
    assert!(matches!(r.premium,O::ConditionalPublication(m) if m.value.is_none()));
    assert!(matches!(r.oi_marked,O::ConditionalPublication(m) if m.value.is_none()));
    assert!(matches!(r.oi_relative,O::ConditionalPublication(m) if m.value.is_some()));
    assert!(matches!(r.basis, O::ConditionalPublication(_)));
    assert!(matches!(r.rpi_quantity, O::ConditionalPublication(_)));
}
#[test]
fn recorded_ingress_loss_cannot_agree_with_a_healthy_selected_trade_gate() {
    let mut f = Fixture::new();
    let l = loss(&mut f, ObservationFamily::ExecutedTrade);
    f.data_mut(ObservationFamily::ExecutedTrade).losses.push(l);
    let r = f.run();
    assert!(matches!(r.basis, O::Diverged(_)));
    assert!(matches!(r.rpi_quantity, O::Diverged(_)));
    assert!(matches!(r.premium, O::ConditionalPublication(_)));
}
#[test]
fn unknown_loss_scope_is_conservative_only_for_potential_dependencies() {
    let mut f = Fixture::new();
    f.data_mut(ObservationFamily::ReferencePrice)
        .losses
        .push(ObservationLossLineage::legacy(7, 99, 900, 900));
    let r = f.run();
    assert_eq!(r.premium, O::RecordedOnly(L::UnresolvedLossScope));
    assert_eq!(r.oi_marked, O::RecordedOnly(L::UnresolvedLossScope));
    assert!(matches!(r.oi_relative, O::ConditionalPublication(_)));
    assert!(matches!(r.rpi_share, O::ConditionalPublication(_)));
}
#[test]
fn unrelated_quality_namespace_loss_does_not_become_a_provider_value_gap() {
    let mut f = Fixture::new();
    let mut l = loss(&mut f, ObservationFamily::CurrentOpenInterest);
    let source = l.source_scope.unwrap().source;
    l.source_scope = Some(ObservationLossSource {
        source,
        kind: K::Quality,
    });
    f.data_mut(ObservationFamily::CurrentOpenInterest)
        .losses
        .push(l);
    assert!(matches!(f.run().oi_relative, O::ConditionalPublication(_)));
}

#[test]
fn a_point_gap_between_previous_and_current_only_invalidates_relative_oi() {
    let mut f = Fixture::new();
    let mut l = loss(&mut f, ObservationFamily::CurrentOpenInterest);
    l.receive_time_us = 375;
    l.event_time_us = 375;
    f.data_mut(ObservationFamily::CurrentOpenInterest)
        .losses
        .push(l);
    f.observed
        .publication_qualification
        .as_mut()
        .unwrap()
        .open_interest
        .as_mut()
        .unwrap()
        .relative_current = false;
    veto(&mut f.observed.open_interest.as_mut().unwrap().relative_change);
    let r = f.run();
    assert!(matches!(r.oi_relative,O::ConditionalPublication(m) if m.value.is_none()));
    assert!(matches!(r.oi_marked,O::ConditionalPublication(m) if m.value.is_some()));
    assert!(matches!(r.premium, O::ConditionalPublication(_)));
}
