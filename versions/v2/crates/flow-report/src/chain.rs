//! The chain log as text: verdicts, vetoing rules, reward-to-risk bands,
//! the taker entry against the resting one and the closed trades.
//!
//! Gross result of a followed path, in basis points: its target when it
//! reached the target, minus its stop when it reached the stop, its
//! return at the timeout otherwise; censored paths are not counted.
//! Nothing here is net of fees: the taker entry would pay the taker fee
//! and half the spread, the resting one the maker fee.
use std::collections::BTreeMap;
use std::fmt::Write as _;

use v2_execution_store::FlowRow;

#[path = "chain_tables.rs"]
mod tables;

/// The lower edges of the reward-to-risk bands.
pub const REWARD_RISK_BANDS: [f64; 4] = [0.0, 1.0, 1.5, 2.0];

/// The whole chain section for `rows`, oldest first.
#[must_use]
pub fn chain_section(rows: &[FlowRow]) -> String {
    if rows.is_empty() {
        return "no rows yet\n".to_owned();
    }
    let mut out = String::new();
    out.push_str("-- candidates by source and verdict --\n");
    out.push_str(&tables::verdicts(rows));
    out.push_str("\n-- vetoing rules of Risk (a candidate may name several) --\n");
    out.push_str(&tables::rules(rows));
    out.push_str("\n-- followed taker paths by reward-to-risk band, gross of costs --\n");
    out.push_str(&tables::bands(rows));
    out.push_str("\n-- taker entry against resting entry, gross of costs --\n");
    out.push_str(&tables::styles(rows));
    out.push_str("\n-- closed simulated trades --\n");
    out.push_str(&tables::trades(rows));
    out
}

/// The number written as `key=` in a row detail.
pub(crate) fn number(detail: &str, key: &str) -> Option<f64> {
    detail.split(';').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then(|| value.parse().ok()).flatten()
    })
}

/// Counts of the ends of a group of followed paths and their gross sum.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ends {
    pub(crate) target: usize,
    pub(crate) stop: usize,
    pub(crate) timeout: usize,
    pub(crate) censored: usize,
    gross_sum: f64,
}

impl Ends {
    /// Counts one path that ended `verdict` with these barriers.
    pub(crate) fn add(&mut self, verdict: &str, detail: &str, target: f64, stop: f64) {
        match verdict {
            "Target" => {
                self.target += 1;
                self.gross_sum += target;
            }
            "Stop" => {
                self.stop += 1;
                self.gross_sum -= stop;
            }
            "Timeout" => {
                self.timeout += 1;
                self.gross_sum += number(detail, "return_bps").unwrap_or(0.0);
            }
            _ => self.censored += 1,
        }
    }

    pub(crate) fn text(&self) -> String {
        let ended = self.target + self.stop + self.timeout;
        let mean = if ended == 0 {
            "-".to_owned()
        } else {
            format!("{:+.2}", self.gross_sum / ended as f64)
        };
        let mut out = String::new();
        let _ = write!(
            out,
            "target={} stop={} timeout={} censored={} mean_gross_bps={mean}",
            self.target, self.stop, self.timeout, self.censored
        );
        out
    }
}

pub(crate) type Counts = BTreeMap<String, usize>;
