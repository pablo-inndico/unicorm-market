//! Placements are facts of candidate rows. Terminal counts include every
//! observed terminal in the bounded page, even when its candidate is outside the page.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::{Ends, PathKey, SOURCES, number, of, path_key};
use v2_execution_store::FlowRow;

struct Candidate<'a> {
    key: PathKey<'a>,
    target: f64,
    stop: f64,
    taker_placed: Option<bool>,
    resting_placed: Option<bool>,
}

impl<'a> Candidate<'a> {
    fn from_row(row: &'a FlowRow) -> Option<Self> {
        let placement = |key: &str| match number(&row.detail, key) {
            Some(1.0) => Some(true),
            Some(0.0) => Some(false),
            _ => None,
        };
        Some(Self {
            key: path_key(row),
            target: number(&row.detail, "target_bps")?,
            stop: number(&row.detail, "stop_bps")?,
            taker_placed: placement("taker_placed"),
            resting_placed: placement("resting_placed"),
        })
    }
}

pub(in crate::chain) fn styles(rows: &[FlowRow]) -> String {
    let mut out = String::new();
    for source in SOURCES {
        let candidates: Vec<_> = of(rows, "candidate")
            .filter(|r| r.source == source)
            .filter_map(Candidate::from_row)
            .collect();
        let barriers: BTreeMap<_, _> = candidates
            .iter()
            .map(|c| (c.key, (c.target, c.stop)))
            .collect();
        for (kind, label) in [("resolved", "taker"), ("passive", "passive")] {
            let resting = kind == "passive";
            let mut terminal_keys = BTreeSet::new();
            let (mut terminals, mut orphans, mut fills, mut nonfills) = (0, 0, 0, 0);
            let mut ends = Ends::default();
            for row in of(rows, kind).filter(|r| r.source == source) {
                let key = path_key(row);
                terminal_keys.insert(key);
                terminals += 1;
                let candidate = barriers.get(&key);
                orphans += usize::from(candidate.is_none());
                let (target, stop) = if resting {
                    fills += usize::from(number(&row.detail, "filled_at_us").is_some());
                    if row.verdict == "NotFilled" {
                        nonfills += 1;
                        continue;
                    }
                    (
                        number(&row.detail, "target_bps"),
                        number(&row.detail, "stop_bps"),
                    )
                } else {
                    (candidate.map(|b| b.0), candidate.map(|b| b.1))
                };
                ends.add(&row.verdict, &row.detail, target, stop);
            }
            if candidates.is_empty() && terminals == 0 {
                continue;
            }
            let (mut placements, mut unmatched, mut unknown) = (0, 0, 0);
            for c in &candidates {
                let placed = if resting {
                    c.resting_placed
                } else {
                    c.taker_placed
                };
                match placed {
                    Some(true) => {
                        placements += 1;
                        unmatched += usize::from(!terminal_keys.contains(&c.key));
                    }
                    None => unknown += 1,
                    Some(false) => {}
                }
            }
            let _ = write!(
                out,
                "{source:<6}  {label:<7}  placement_rows={placements} pending_or_unobserved={unmatched} terminal_rows={terminals} orphan_terminals={orphans} candidate_placement_unknown={unknown}"
            );
            if resting {
                let _ = write!(out, " observed_fills={fills} observed_nonfills={nonfills}");
            }
            let _ = writeln!(out, " {}", ends.text());
        }
    }
    out
}
