use super::*;

#[test]
fn cold_cache_and_one_fresh_leg_stay_unknown_until_both_legs_are_actually_committed() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    f.cold();
    assert_eq!(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        None
    );
    assert_eq!(
        f.ingress.try_publish(f.item(Input::Rich, 1, 3, 60_060.0)),
        IngressOutcome::Accepted
    );
    f.consume();
    assert_eq!(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        None
    );
    f.reference
        .on_timer(f.reference.snapshot().unwrap().published_at_us)
        .unwrap();
    assert_eq!(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        None
    );
    assert_eq!(
        f.ingress.try_publish(f.item(Input::Spot, 1, 2, 60_000.0)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        None,
        "enqueue is not a fresh Spot witness"
    );
    f.consume();
    close(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        10.0,
    );
}

#[test]
fn identical_settings_values_in_another_allocation_cannot_supply_the_current_witness() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    let foreign = f.other_owner();
    assert_eq!(
        f.publish_owner(&foreign)
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        None
    );
}

#[test]
fn max_partial_domain_advancement_cannot_mint_a_publication_witness() {
    let mut f = Fixture::new();
    f.seed(Input::Rich, 1);
    f.exhaust_admission();
    let raw = f.reference.snapshot();
    let observation = f.item(Input::Rich, 1, 3, 60_060.0).observation;
    assert!(f.reference.apply(observation, crate::now_us()).is_err());
    assert_eq!(
        f.reference.snapshot(),
        raw,
        "MAX-partial advanced domain keeps older raw cache"
    );
    close(
        f.publish()
            .reference
            .unwrap()
            .spot_perpetual_basis
            .metric
            .value,
        5.0,
    );
}
