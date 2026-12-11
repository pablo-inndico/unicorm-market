//! The audit of roles: a piece speaks for a slow role only over a window
//! that long, and declares no more history than existed.
use v2_entry_signals::HorizonRole::{Context, Thesis};

use crate::rolling_spec::replay;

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
    for name in ["trend", "cvd", "flow_persistence", "oi_delta_regime"] {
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
        1 + 16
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
