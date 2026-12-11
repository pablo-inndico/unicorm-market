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
    // None of the mapped pieces speaks for the thesis, so no side is named.
    assert_eq!(
        record.call(),
        Call::NoTrade(NoCall::Fusion(NoTrade::NoThesis))
    );
}

#[test]
fn a_stale_or_invalid_book_is_no_trade_with_that_reason_and_nothing_is_evaluated() {
    use v2_runtime_core::BookValidity;
    let settings = settings("direction.mode = measure");
    let stale = DecisionInput::freeze(&market(), &evidence(), T0 + 2_040_001, &settings);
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
