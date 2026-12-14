//! Tables of the direction scoreboard: does a reading of the live
//! picture tell the side the price took afterwards? A CHECK made after
//! the fact from the recorded measurements; nothing here is read back by
//! the fusion, the chain or Risk.
//!
//! Each row is one group of recorded measurements scored by
//! `entry-signals::score` at the three horizons of `scoreboard`, next to
//! the clock control at the same instants, with its sample counts.
//! By share band: every measurement, also those that named no side,
//! takes the side that holds the larger share and falls in the band of
//! that share: `[0.5, 0.6)`, `[0.6, 0.7)`, `[0.7, 0.8)`, `[0.8, 1]`.
//! By state of the move: the side is the sign of the thesis net and the
//! group is the label of the state.
//! By family: the side is the sign of the sum of the signed strengths of
//! the Thesis pieces of that family alone.
//! Honest limits: rows of one table overlap in time, a horizon holds few
//! independent samples in a day (`standard_error_bps` counts them), and a
//! table read many ways will show a lucky row.
use std::collections::BTreeMap;

use v2_entry_signals::{Direction, RecordedDecision, Scorecard, score};
use v2_operation_settings::OperationSnapshot;

use crate::LogRecord;

/// The lower edges of the share bands.
pub const SHARE_BANDS: [f64; 4] = [0.5, 0.6, 0.7, 0.8];

/// The three tables, each row a group and its scorecard.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreTables {
    /// By band of the larger share, in the order of `SHARE_BANDS`.
    pub by_share: [Scorecard; 4],
    /// By label of the state of the move.
    pub by_move_state: BTreeMap<String, Scorecard>,
    /// By evidence family alone.
    pub by_family: BTreeMap<String, Scorecard>,
}

/// `records` as decisions whose side is whatever `side` reads in each.
fn decisions(
    records: &[LogRecord],
    side: impl Fn(&LogRecord) -> Option<Direction>,
) -> Vec<RecordedDecision> {
    let decision = |record: &LogRecord| {
        Some(RecordedDecision {
            at_us: record.instant_us,
            reference_price: record.reference_price?,
            side: side(record),
        })
    };
    records.iter().filter_map(decision).collect()
}

fn side_of(value: f64) -> Option<Direction> {
    if value > 0.0 {
        Some(Direction::Up)
    } else if value < 0.0 {
        Some(Direction::Down)
    } else {
        None
    }
}

/// The sum of the Thesis votes of `family` in `record`.
fn family_net(record: &LogRecord, family: &str) -> f64 {
    let thesis = record
        .pieces
        .iter()
        .filter(|piece| piece.role == "Thesis" && piece.family == family);
    thesis.map(|piece| piece.signed_strength).sum()
}

/// The tables of `records`, which are ordered by time.
#[must_use]
pub fn score_tables(records: &[LogRecord], settings: &OperationSnapshot) -> ScoreTables {
    let path: Vec<_> = decisions(records, |_| None)
        .iter()
        .map(|line| v2_entry_signals::PricePoint {
            at_us: line.at_us,
            price: line.reference_price,
        })
        .collect();
    let scored = |side: &dyn Fn(&LogRecord) -> Option<Direction>| {
        score(&decisions(records, side), &path, settings)
    };
    let band = |index: usize| {
        let (low, high) = (SHARE_BANDS[index], SHARE_BANDS.get(index + 1));
        scored(&|record| {
            let (long, short) = (record.live.long_share, record.live.short_share);
            let larger = long.max(short);
            let inside = larger >= low && high.is_none_or(|high| larger < *high);
            side_of(long - short).filter(|_| inside)
        })
    };
    let mut names: (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    for record in records {
        names.0.push(&record.live.move_state);
        let thesis = record.pieces.iter().filter(|piece| piece.role == "Thesis");
        names.1.extend(thesis.map(|piece| piece.family.as_str()));
    }
    let state = |label: &str| {
        scored(&|record| {
            let net = record
                .live
                .thesis_net
                .filter(|_| record.live.move_state == label);
            net.and_then(side_of)
        })
    };
    let family = |name: &str| scored(&|record| side_of(family_net(record, name)));
    let table =
        |names: Vec<&str>, row: &dyn Fn(&str) -> Scorecard| -> BTreeMap<String, Scorecard> {
            let names: std::collections::BTreeSet<&str> = names.into_iter().collect();
            let named = names.into_iter().filter(|name| !name.is_empty());
            named.map(|name| (name.to_owned(), row(name))).collect()
        };
    ScoreTables {
        by_share: [band(0), band(1), band(2), band(3)],
        by_move_state: table(names.0, &state),
        by_family: table(names.1, &family),
    }
}

#[cfg(test)]
#[path = "tables_spec.rs"]
mod spec;
