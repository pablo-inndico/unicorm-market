//! The rows of the conviction-managed position (`entry-flow::exposure`):
//! one per change, of kind `position` and source `exposure`. The close row
//! carries the keys the Shadows panel reads for any closed position.
use std::fmt::Write as _;
use v2_entry_flow::{ChangeKind, ExposureChange};
use v2_entry_signals::Direction;

use crate::flow_rows::Row;

/// The row of one change.
pub(crate) fn exposure(change: &ExposureChange) -> Row {
    let side = match change.side {
        Direction::Up => "long",
        Direction::Down => "short",
    };
    let verdict = match change.kind {
        ChangeKind::Opened => "Opened",
        ChangeKind::Added => "Added",
        ChangeKind::Reduced => "Reduced",
        ChangeKind::Closed => "Closed",
    };
    let net = change.realised_quote - change.fees_quote;
    let peak = change.peak_quote.max(f64::MIN_POSITIVE);
    let mut detail = format!(
        "mid={};entry_mid={};opened_at_us={};held_s={};before_quote={};after_quote={};\
         notional_quote={};gross_quote={};cost_quote={};net_quote={};result_bps={};\
         net_bps={};unrealised_quote={};conviction={}",
        change.mid,
        change.average_entry,
        change.opened_at_us,
        change.at_us.saturating_sub(change.opened_at_us) / 1_000_000,
        change.before_quote,
        change.after_quote,
        change.peak_quote,
        change.realised_quote,
        change.fees_quote,
        net,
        change.realised_quote / peak * 10_000.0,
        net / peak * 10_000.0,
        change.unrealised_quote,
        change.conviction,
    );
    if let Some(rank) = change.rank {
        let _ = write!(detail, ";rank={rank}");
    }
    if let Some(a) = change.activity {
        let _ = write!(detail, ";sigma_bps={};room={}", a.sigma_bps, a.room);
        if let Some(expansion) = a.expansion {
            let _ = write!(detail, ";expansion={expansion}");
        }
        if let Some(rank) = a.rank {
            let _ = write!(detail, ";sigma_rank={rank}");
        }
    }
    if change.kind == ChangeKind::Opened {
        let _ = write!(detail, ";trigger=conviction");
    }
    if change.kind == ChangeKind::Closed {
        let _ = write!(detail, ";reason=conviction_turned");
    }
    for (name, z) in &change.scores {
        let _ = write!(detail, ";z_{name}={z}");
    }
    (
        change.at_us,
        "position",
        "exposure",
        side,
        verdict.to_owned(),
        String::new(),
        detail,
    )
}

#[cfg(test)]
mod spec {
    use super::exposure;
    use v2_entry_flow::{ChangeKind, ExposureChange};
    use v2_entry_signals::Direction;

    #[test]
    fn a_close_carries_the_net_in_dollars_and_bps_of_the_peak() {
        let row = exposure(&ExposureChange {
            kind: ChangeKind::Closed,
            side: Direction::Down,
            at_us: 70_000_000,
            mid: 99.0,
            opened_at_us: 10_000_000,
            before_quote: 50.0,
            after_quote: 0.0,
            peak_quote: 50.0,
            average_entry: 100.0,
            realised_quote: 0.5,
            fees_quote: 0.05,
            unrealised_quote: 0.0,
            conviction: 0.01,
            rank: Some(0.2),
            scores: vec![("thesis", -1.5)],
            activity: None,
        });
        assert_eq!(
            (row.1, row.2, row.3, row.4.as_str()),
            ("position", "exposure", "short", "Closed")
        );
        assert!(row.6.contains(";held_s=60;"));
        assert!(row.6.contains(";net_quote=0.45;"), "{}", row.6);
        assert!(row.6.contains(";net_bps=90.0"), "{}", row.6);
        assert!(
            row.6.ends_with(";reason=conviction_turned;z_thesis=-1.5"),
            "{}",
            row.6
        );
    }
}
