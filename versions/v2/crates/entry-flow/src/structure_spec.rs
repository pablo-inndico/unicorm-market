//! Structure moves the barriers inside the volatility frame and refuses
//! a candidate whose path has no room or does not pay its risk.
use v2_operation_settings::OperationCandidate;

use super::{Around, NoPlace, place_on_structure, reward_risk};

const COST: f64 = 7.0;

fn placed(sigma: f64, ahead: Option<f64>, behind: Option<f64>) -> Result<(f64, f64), NoPlace> {
    // A ratio of one: what is left after costs must pay the risk.
    let keys = OperationCandidate::parse("structure.min_reward_risk = 1").unwrap();
    let keys = keys.accept(1).unwrap();
    let zones = Around {
        ahead_bps: ahead,
        behind_bps: behind,
    };
    place_on_structure(
        sigma,
        zones,
        COST,
        &keys.barriers,
        &keys.direction.structure,
    )
    .map(|barriers| (barriers.target_bps, barriers.stop_bps))
}

#[test]
fn without_zones_the_volatility_barriers_stand() {
    // sigma 40: target 1.5 x 40, stop 1.0 x 40.
    assert_eq!(placed(40.0, None, None), Ok((60.0, 40.0)));
    assert_eq!(placed(f64::NAN, None, None), Err(NoPlace::NoVolatility));
}

#[test]
fn the_stop_goes_just_beyond_the_supporting_zone_inside_the_volatility_limits() {
    // A floor 20 bps behind: the stop sits 5 bps beyond it.
    assert_eq!(placed(40.0, None, Some(20.0)), Ok((60.0, 25.0)));
    // Too near (under stop_min 8) or too far (over stop_max 80): the
    // volatility stop stands.
    assert_eq!(placed(40.0, None, Some(2.0)), Ok((60.0, 40.0)));
    assert_eq!(placed(40.0, None, Some(76.0)), Ok((60.0, 40.0)));
}

#[test]
fn the_target_is_the_opposing_zone_when_it_is_nearer() {
    assert_eq!(placed(40.0, Some(50.0), Some(20.0)), Ok((50.0, 25.0)));
    assert_eq!(placed(40.0, Some(90.0), None), Ok((60.0, 40.0)));
}

#[test]
fn an_opposing_zone_nearer_than_the_room_for_costs_refuses_with_its_own_reason() {
    // Three times the cost of 7 is 21 bps of room.
    assert_eq!(
        placed(40.0, Some(20.9), Some(20.0)),
        Err(NoPlace::ZoneTooClose)
    );
    // With the room but too little left after costs it is the other
    // reason: (21 - 7) / (13 + 7) < 1.
    assert_eq!(
        placed(40.0, Some(21.0), Some(8.0)),
        Err(NoPlace::RewardRiskTooLow)
    );
    assert_eq!(placed(40.0, Some(30.0), Some(8.0)), Ok((30.0, 13.0)));
}

#[test]
fn a_candidate_that_does_not_pay_its_risk_after_costs_is_refused() {
    // Target 30 and stop 20 at sigma 20: (30 - 7) / (20 + 7) < 1.
    assert_eq!(placed(20.0, None, None), Err(NoPlace::RewardRiskTooLow));
    // A floor 4 bps behind is under the smallest stop; one 6 bps behind
    // gives a stop of 11: (30 - 7) / (11 + 7) > 1.
    assert_eq!(placed(20.0, None, Some(6.0)), Ok((30.0, 11.0)));
    let (target_bps, stop_bps) = placed(20.0, None, Some(6.0)).unwrap();
    let barriers = crate::Barriers {
        target_bps,
        stop_bps,
        sigma_bps: 20.0,
    };
    assert!((reward_risk(&barriers, COST) - 23.0 / 18.0).abs() < 1e-12);
}
