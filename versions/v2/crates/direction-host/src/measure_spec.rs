//! One immutable measurement record per decision instant.
use v2_entry_signals::NoTrade;

use crate::edge_spec::T0;
use crate::input_spec::{evidence, market, settings};
use crate::{Call, DecisionInput, Measurement, NoCall, measure};

const NOW: u64 = T0 + 50_000;

pub(crate) fn measured(text: &str) -> Option<Measurement> {
    let settings = settings(text);
    measure(
        &DecisionInput::freeze(&market(), &evidence(), NOW, &settings),
        &settings,
    )
}

#[test]
fn nothing_is_produced_unless_the_mode_is_measure() {
    assert_eq!(measured(""), None);
    assert_eq!(measured("direction.mode = off"), None);
    assert!(measured("direction.mode = measure").is_some());
}

#[test]
fn the_record_carries_every_piece_the_zones_the_instant_and_the_settings_used() {
    use v2_entry_signals::Direction;
    let record = measured("direction.mode = measure").unwrap();
    let voted: Vec<_> = record
        .evidence()
        .iter()
        .map(|e| (e.piece(), e.vote_at(T0)))
        .filter(|(_, vote)| vote.is_some())
        .collect();
    let up = Some(Direction::Up);
    assert_eq!(
        voted,
        [
            ("trade_imbalance", up),
            ("trade_count_imbalance", up),
            ("multi_level_ofi", up),
            ("liquidation_imbalance", up),
            ("spot_perp_basis", up),
        ]
    );
    assert!(record.skipped().is_empty());
    let zones = record.zones().expect("a valid book gives a zone map");
    let ceiling = zones.ceiling().expect("the deep ask band is a ceiling");
    assert!(ceiling.distance_bps() > 4.0 && ceiling.distance_bps() < 8.0);
    assert_eq!((ceiling.strength(), zones.floor()), (1.0, None));
    assert_eq!(record.reference_price(), Some(100.0));
    assert_eq!(record.instant_us(), T0);
    assert_eq!(
        record.settings_fingerprint(),
        settings("direction.mode = measure").fingerprint()
    );
    // Without a rolling state every other piece warms up, so nothing
    // speaks for the thesis yet and no side is named.
    assert_eq!(
        record.call(),
        Call::NoTrade(NoCall::WarmingUp(v2_entry_signals::HorizonRole::Thesis))
    );
}

#[test]
fn a_stale_or_invalid_book_is_no_trade_with_that_reason_and_nothing_is_evaluated() {
    use v2_runtime_core::BookValidity;
    let settings = settings("direction.mode = measure");
    let stale = DecisionInput::freeze(&market(), &evidence(), T0 + 3_040_001, &settings);
    let record = measure(&stale, &settings).unwrap();
    assert_eq!(
        record.call(),
        Call::NoTrade(NoCall::Book(BookValidity::Stale))
    );
    assert!(record.evidence().is_empty() && record.zones().is_none());
    assert_eq!(record.reference_price(), None);
    for validity in [BookValidity::GapDetected, BookValidity::Unavailable] {
        let mut broken = market();
        broken.validity = validity;
        let input = DecisionInput::freeze(&broken, &evidence(), NOW, &settings);
        let record = measure(&input, &settings).unwrap();
        assert_eq!(record.call(), Call::NoTrade(NoCall::Book(validity)));
        assert!(record.evidence().is_empty());
    }
}

#[test]
fn the_same_snapshot_gives_the_same_record_and_leaves_the_input_as_it_was() {
    let settings = settings("direction.mode = measure");
    let input = DecisionInput::freeze(&market(), &evidence(), NOW, &settings);
    let before = input.clone();
    let first = measure(&input, &settings);
    assert_eq!(measure(&input, &settings), first);
    assert_eq!(input, before);
    let again = DecisionInput::freeze(&market(), &evidence(), NOW, &settings);
    assert_eq!(measure(&again, &settings), first);
}

#[test]
fn a_mirrored_snapshot_gives_the_mirrored_record() {
    use crate::edge_spec::{book, put, quote};
    use v2_runtime_core::MeasurementUnit::{BasisPoints, Ratio};
    let settings = settings("direction.mode = measure");
    let mut down = evidence();
    put(
        &mut down.executed_flow,
        "buy_sell_imbalance",
        Some(-0.6),
        Ratio,
    );
    put(
        &mut down.executed_flow,
        "side_persistence",
        Some(-0.4),
        Ratio,
    );
    put(
        &mut down.spot_perpetual,
        "divergence_bps",
        Some(-4.0),
        BasisPoints,
    );
    quote(&mut down.liquidity, "multi_level_ofi_quote", -30.0);
    quote(&mut down.liquidity, "depth_addition_quote", 40.0);
    quote(&mut down.liquidity, "depth_reduction_quote", 70.0);
    quote(
        &mut down.forced_flow,
        "observed_buy_liquidation_quote",
        100.0,
    );
    quote(
        &mut down.forced_flow,
        "observed_sell_liquidation_quote",
        900.0,
    );
    // Every price reflected through the midpoint, sides swapped.
    let flipped = book(
        &[(99.98, 3.0), (99.92, 9.0)],
        &[(100.02, 2.0), (100.07, 1.0)],
    );

    let up = measure(
        &DecisionInput::freeze(&market(), &evidence(), NOW, &settings),
        &settings,
    )
    .unwrap();
    let mirror = measure(
        &DecisionInput::freeze(&flipped, &down, NOW, &settings),
        &settings,
    )
    .unwrap();
    assert_eq!(mirror.call(), up.call());
    for (ours, theirs) in up.evidence().iter().zip(mirror.evidence()) {
        assert_eq!(ours.piece(), theirs.piece());
        let (ours, theirs) = (ours.signed_strength_at(T0), theirs.signed_strength_at(T0));
        assert!(
            ours >= 0.0 && (ours + theirs).abs() < 1e-12,
            "{ours} {theirs}"
        );
    }
    let (up, mirror) = (up.zones().unwrap(), mirror.zones().unwrap());
    let (ceiling, floor) = (up.ceiling().unwrap(), mirror.floor().unwrap());
    assert!((ceiling.distance_bps() - floor.distance_bps()).abs() < 1e-6);
    assert_eq!(
        (ceiling.strength(), up.floor()),
        (floor.strength(), mirror.ceiling())
    );
}

#[test]
fn an_input_frozen_under_other_settings_is_not_measured_as_if_it_were_ours() {
    let ours = settings("direction.mode = measure");
    let theirs = settings("direction.mode = measure\nfusion.min_families = 3");
    let input = DecisionInput::freeze(&market(), &evidence(), NOW, &theirs);
    let record = measure(&input, &ours).unwrap();
    assert_eq!(
        record.call(),
        Call::NoTrade(NoCall::Fusion(NoTrade::ForeignSettings))
    );
    assert!(record.evidence().is_empty());
    assert_eq!(record.skipped().len(), 49);
    assert_eq!(record.settings_fingerprint(), theirs.fingerprint());
}

#[test]
fn a_call_reads_as_one_fixed_word_for_a_monitor() {
    use v2_entry_signals::{Direction, HorizonRole};
    use v2_runtime_core::BookValidity;
    let side = |direction| Call::Side {
        direction,
        strength: 0.4,
    };
    let none = |reason| Call::NoTrade(reason);
    let words = [
        side(Direction::Up).word(),
        side(Direction::Down).word(),
        none(NoCall::WarmingUp(HorizonRole::Thesis)).word(),
        none(NoCall::WarmingUp(HorizonRole::Context)).word(),
        none(NoCall::Book(BookValidity::GapDetected)).word(),
        none(NoCall::Fusion(NoTrade::NoThesis)).word(),
    ];
    let expected = [
        "long",
        "short",
        "warming_up_thesis",
        "warming_up_context",
        "book_invalid",
        "no_trade",
    ];
    assert_eq!(words, expected);
}
