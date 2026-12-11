//! The plain form keeps what a reader of the log needs.
use v2_entry_signals::Direction;

use crate::fixtures::T0;

#[test]
fn the_plain_form_keeps_the_call_the_zones_and_every_piece_by_name() {
    let records = crate::scenario_spec::sustained(1.0);
    let (early, late) = (records[5].log(), records.last().unwrap().log());

    assert_eq!((early.side, early.strength), (None, None));
    assert_eq!(early.reason, "WarmingUp(Context)");
    assert_eq!(early.instant_us, records[5].instant_us());
    assert!(early.instant_us > T0);
    assert_eq!(early.decision().unwrap().side, None);

    assert_eq!(late.side, Some(Direction::Up));
    assert!(late.strength.unwrap() > 0.3 && late.reason.is_empty());
    assert_eq!(
        late.settings_fingerprint,
        records.last().unwrap().settings_fingerprint()
    );
    assert_eq!(
        late.reference_price,
        records.last().unwrap().reference_price()
    );
    let decision = late.decision().unwrap();
    assert_eq!(
        (decision.at_us, decision.side),
        (late.instant_us, late.side)
    );
    assert_eq!(late.pieces.len(), 32);
    assert!(late.skipped.is_empty());
    let named = |name: &str| late.pieces.iter().find(|row| row.piece == name).unwrap();
    let cvd = named("cvd@thesis");
    assert_eq!(
        (cvd.role.as_str(), cvd.family.as_str()),
        ("Thesis", "OrderFlow")
    );
    assert!(cvd.signed_strength > 0.0 && cvd.abstention.is_empty());
    let slow = named("trend@context_long");
    assert_eq!(
        (slow.signed_strength, slow.abstention.as_str()),
        (0.0, "WarmingUp")
    );
}

#[test]
fn the_plain_form_keeps_the_live_picture_of_the_instant() {
    let records = crate::scenario_spec::sustained(1.0);
    let record = records.last().unwrap();
    let (live, reading) = (record.log().live, record.agreement());
    assert!(live.long_share >= 0.6);
    assert_eq!(live.long_share, reading.long_share());
    assert_eq!(live.short_share, reading.short_share());
    assert_eq!(live.conflict, reading.conflict());
    assert_eq!(live.context_for, reading.context_for());
    assert_eq!(live.context_against, reading.context_against());
    assert_eq!(live.thesis_net, reading.thesis_net());
    assert_eq!(live.context_nets, reading.context_nets());
    assert_eq!(
        (live.risk_net, live.timing_net),
        (reading.risk_net(), reading.timing_net())
    );
    let state = record.move_state();
    assert_eq!(live.move_state, state.label().word());
    assert_eq!(
        (live.move_with, live.move_against),
        (state.with(), state.against())
    );
    let picture = record.picture();
    assert_eq!(live.basis_bps, picture.basis_bps);
    assert_eq!(live.liquidation_imbalance, picture.liquidation_imbalance);
}
