//! The tables score each reading of the live picture on what the price
//! did afterwards, next to the clock control.
use v2_entry_signals::Direction;

use super::{ScoreTables, score_tables};
use crate::input_spec::settings;
use crate::{LiveRow, LogRecord, PieceRow};

const MINUTE: u64 = 60_000_000;
const T0: u64 = 1_796_774_400_000_000;

fn piece(family: &str, role: &str, signed_strength: f64) -> PieceRow {
    PieceRow {
        piece: format!("{family}@thesis"),
        role: role.to_owned(),
        family: family.to_owned(),
        signed_strength,
        abstention: String::new(),
    }
}

/// One record a minute for an hour on a price that rises 1 bp a minute.
/// In the first half the longs hold 0.75 and the move continues; in the
/// second the shorts hold 0.85 and it reverts. Order flow votes up and
/// the price trend down throughout; the liquidity vote is not a Thesis.
fn records() -> Vec<LogRecord> {
    let record = |minute: u64| {
        let first = minute < 30;
        let long_share = if first { 0.75 } else { 0.15 };
        LogRecord {
            instant_us: T0 + minute * MINUTE,
            settings_fingerprint: 1,
            reference_price: Some(100.0 * (1.0 + minute as f64 / 10_000.0)),
            side: (minute % 2 == 0).then_some(Direction::Up),
            strength: None,
            reason: String::new(),
            ceiling: None,
            floor: None,
            live: LiveRow {
                long_share,
                short_share: 1.0 - long_share,
                thesis_net: Some(if first { 0.3 } else { -0.3 }),
                move_state: if first { "continues" } else { "reverts" }.to_owned(),
                ..LiveRow::default()
            },
            pieces: vec![
                piece("OrderFlow", "Thesis", 0.4),
                piece("OrderFlow", "Thesis", 0.2),
                piece("Structure", "Thesis", -0.5),
                piece("Liquidity", "Timing", -0.9),
            ],
            skipped: Vec::new(),
            pressure: None,
        }
    };
    (0..60).map(record).collect()
}

fn tables() -> ScoreTables {
    score_tables(&records(), &settings(""))
}

#[test]
fn every_measurement_is_scored_in_the_band_of_its_larger_share() {
    let tables = tables();
    let [low, mid, high, top] = tables.by_share;
    assert_eq!((low.piece()[0].samples(), mid.piece()[0].samples()), (0, 0));
    // Thirty minutes of longs at 0.75: all have a price five minutes on.
    let five = high.piece()[0];
    assert_eq!((five.samples(), five.hit_rate()), (30, Some(1.0)));
    assert!((five.mean_signed_bps().unwrap() - 5.0).abs() < 0.05);
    // Shorts at 0.85 on a rising price: the 25 with a later price all miss.
    let five = top.piece()[0];
    assert_eq!((five.samples(), five.hit_rate()), (25, Some(0.0)));
    // Twenty minutes on, fewer of them still have a later price.
    assert_eq!(
        (high.piece()[2].samples(), top.piece()[2].samples()),
        (30, 10)
    );
    // The control is scored at the same instants.
    assert_eq!(high.control()[0].samples(), 30);
    assert!(high.control()[0].hit_rate().unwrap() < 0.6);
}

#[test]
fn the_state_of_the_move_is_scored_on_the_side_of_the_thesis() {
    let tables = tables();
    let states: Vec<&str> = tables.by_move_state.keys().map(String::as_str).collect();
    assert_eq!(states, ["continues", "reverts"]);
    let continues = tables.by_move_state["continues"].piece()[1];
    assert_eq!((continues.samples(), continues.hit_rate()), (30, Some(1.0)));
    let reverts = tables.by_move_state["reverts"].piece()[1];
    assert_eq!((reverts.samples(), reverts.hit_rate()), (20, Some(0.0)));
}

#[test]
fn each_family_is_scored_alone_on_its_thesis_votes() {
    let tables = tables();
    let families: Vec<&str> = tables.by_family.keys().map(String::as_str).collect();
    assert_eq!(families, ["OrderFlow", "Structure"]);
    let flow = tables.by_family["OrderFlow"];
    let trend = tables.by_family["Structure"];
    assert_eq!(
        (flow.piece()[0].samples(), flow.piece()[0].hit_rate()),
        (55, Some(1.0))
    );
    assert_eq!(trend.piece()[0].hit_rate(), Some(0.0));
    let advantage = flow.advantage_bps()[0].unwrap();
    assert!(advantage > 4.0, "{advantage}");
    assert_eq!(tables, self::tables());
}
