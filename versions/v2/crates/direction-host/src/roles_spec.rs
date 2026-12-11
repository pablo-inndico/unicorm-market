//! The audit of roles: a piece speaks for a slow role only over a window
//! that long, and declares no more history than existed.
use v2_entry_signals::HorizonRole::{Context, Thesis};

use crate::rolling_spec::replay;
use crate::scenario_spec::sustained;

const MINUTE_US: u64 = 60_000_000;

#[test]
fn every_piece_carries_the_role_its_window_allows() {
    // Ten seconds past UTC midnight plus one minute: nothing slow exists.
    let records = replay("direction.mode = measure", 1.0, 70, 69);
    let record = records.last().unwrap();
    let role_of = |name: &str| {
        let found = record.evidence().iter().find(|read| read.piece() == name);
        found
            .map(|read| read.role())
            .unwrap_or_else(|| panic!("{name}"))
    };
    // A slow piece at its own horizon keeps its role.
    assert_eq!(role_of("hawkes"), Context);
    let rung_pieces = [
        "trend",
        "cvd",
        "flow_persistence",
        "oi_delta_regime",
        "liquidation_pressure",
        "spot_lead",
    ];
    for name in rung_pieces {
        assert_eq!(role_of(&format!("{name}@thesis")), Thesis);
        for rung in ["context_short", "context_mid", "context_long"] {
            assert_eq!(role_of(&format!("{name}@{rung}")), Context);
        }
    }
    // No piece is Thesis or Context over a window shorter than its role.
    let slow = |role| matches!(role, Thesis | Context);
    assert_eq!(
        record
            .evidence()
            .iter()
            .filter(|read| slow(read.role()))
            .count(),
        1 + 24
    );

    // Sixty-nine seconds in, no piece declares more history than that.
    let longest = record
        .evidence()
        .iter()
        .map(|read| read.window_us())
        .max()
        .unwrap();
    assert!(longest <= 70_000_000 && longest >= 60_000_000, "{longest}");
    let window_of = |name: &str| {
        let found = record.evidence().iter().find(|read| read.piece() == name);
        found.unwrap().window_us()
    };
    assert_eq!(window_of("liquidity_persistence"), 30_000_000);
    assert_eq!(window_of("queue_depletion"), 0);
    assert!(window_of("trend@context_long") < 2 * MINUTE_US);
}

/// Every piece read from the order book: resting depth, its changes and
/// the queues at the touch.
const BOOK_PIECES: [&str; 8] = [
    "ofi",
    "multi_level_ofi",
    "queue_depletion",
    "best_imbalance",
    "depth_imbalance",
    "depth_delta_pressure",
    "liquidity_persistence",
    "absorption",
];

#[test]
fn the_order_book_times_or_vetoes_and_never_supplies_the_side() {
    use v2_entry_signals::EvidenceFamily::Liquidity;
    use v2_entry_signals::HorizonRole::{Risk, Timing};
    // Forty-five minutes in, every slow rung is covered.
    for record in [
        sustained(1.0).last().unwrap(),
        sustained(-1.0).last().unwrap(),
    ] {
        for name in BOOK_PIECES {
            let read = record.evidence().iter().find(|read| read.piece() == name);
            let role = read.unwrap_or_else(|| panic!("{name}")).role();
            assert!(matches!(role, Risk | Timing), "{name} is {role:?}");
        }
        // Nothing of the liquidity family sits on a slow rung, and no
        // piece of a slow rung is one of the book.
        for read in record.evidence() {
            let slow = matches!(read.role(), Thesis | Context);
            assert!(!(slow && read.family() == Liquidity), "{}", read.piece());
            assert!(
                !(slow && BOOK_PIECES.contains(&read.piece())),
                "{}",
                read.piece()
            );
        }
    }
}

#[test]
fn the_flow_persistence_of_a_slow_rung_reads_aggressor_flow_alone() {
    use crate::grid::{BookLevels, FlowTotals, Sample};
    let sample = |at_us, buy_base, bid_depth_base, ask_depth_base| Sample {
        at_us,
        book: Some(BookLevels {
            mid: 100.0,
            spread_bps: 1.0,
            bid_depth_base,
            ask_depth_base,
        }),
        flow: FlowTotals {
            buy_base,
            ..FlowTotals::default()
        },
        open_interest_base: None,
        beside: crate::grid::Beside::default(),
    };
    let before = sample(0, 1.0, 5.0, 5.0);
    // The same flow under a book leaning one way and the other.
    let bid_heavy = crate::windows::flow_alone(&before, &sample(1, 3.0, 9.0, 1.0)).unwrap();
    let ask_heavy = crate::windows::flow_alone(&before, &sample(1, 3.0, 1.0, 9.0)).unwrap();
    assert_eq!(bid_heavy, ask_heavy);
    assert_eq!(bid_heavy.buy_base, 2.0);
    assert_eq!(bid_heavy.bid_depth_base, bid_heavy.ask_depth_base);
    // The short reading keeps the book: there it only times.
    let short = crate::windows::flow_sample(&before, &sample(1, 3.0, 9.0, 1.0)).unwrap();
    assert_eq!((short.bid_depth_base, short.ask_depth_base), (9.0, 1.0));
}
