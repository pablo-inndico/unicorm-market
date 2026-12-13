//! The chain log as text: verdicts, vetoing rules, reward-to-risk bands,
//! the taker entry against the resting one and the closed trades.
//!
//! Gross result of a followed path, in basis points: its target when it
//! reached the target, minus its stop when it reached the stop, its
//! return at the timeout otherwise; censored paths are not counted.
//! Virtual returns are gross. Planned barrier costs and closed Shadow trades
//! are rendered from their own persisted figures.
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
    let mut counts = BTreeMap::new();
    for row in rows {
        *counts.entry(row.kind.as_str()).or_insert(0usize) += 1;
    }
    out.push_str("Returned row counts");
    for (kind, count) in counts {
        let _ = write!(out, " {kind}={count}");
    }
    out.push('\n');
    out.push_str("-- candidates by source and verdict --\n");
    out.push_str(&tables::verdicts(rows));
    out.push_str("\n-- vetoing rules of Risk (a candidate may name several) --\n");
    out.push_str(&tables::rules(rows));
    out.push_str("\n-- candidate rows by reward-to-risk band and their observed taker outcomes, gross of costs --\n");
    out.push_str(&tables::bands(rows));
    out.push_str(
        "\n-- virtual placements and observed terminals on this page, gross of costs --\n",
    );
    out.push_str(&tables::styles(rows));
    out.push_str("\n-- hypothetical taker-entry plan by candidate (quote currency) --\n");
    out.push_str(&tables::plans(rows));
    out.push_str("\n-- closed simulated trades --\n");
    out.push_str(&tables::trades(rows));
    out.push_str("\n-- fusion candidates by local channel, entry leg and moment --\n");
    out.push_str(&crate::channel_candidates(rows));
    out.push_str("\n-- closed simulated trades by entry leg --\n");
    out.push_str(&crate::trades_by_entry(rows));
    out
}

/// The number written as `key=` in a row detail.
pub(crate) fn number(detail: &str, key: &str) -> Option<f64> {
    detail.split(';').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key)
            .then(|| value.parse::<f64>().ok())
            .flatten()
            .filter(|n| n.is_finite())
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
    gross_samples: usize,
}

impl Ends {
    /// Counts one path that ended `verdict` with these barriers.
    pub(crate) fn add(
        &mut self,
        verdict: &str,
        detail: &str,
        target: Option<f64>,
        stop: Option<f64>,
    ) {
        let gross = match verdict {
            "Target" => {
                self.target += 1;
                target
            }
            "Stop" => {
                self.stop += 1;
                stop.map(|distance| -distance)
            }
            "Timeout" => {
                self.timeout += 1;
                number(detail, "return_bps")
            }
            "Censored" => {
                self.censored += 1;
                None
            }
            _ => None,
        };
        if let Some(value) = gross {
            self.gross_samples += 1;
            self.gross_sum += value;
        }
    }

    pub(crate) fn text(&self) -> String {
        let mean = if self.gross_samples == 0 || !self.gross_sum.is_finite() {
            "-".to_owned()
        } else {
            format!("{:+.2}", self.gross_sum / self.gross_samples as f64)
        };
        let mut out = String::new();
        let _ = write!(
            out,
            "target={} stop={} timeout={} censored={} mean_gross_bps={mean} gross_samples={}",
            self.target, self.stop, self.timeout, self.censored, self.gross_samples
        );
        out
    }
}

pub(crate) type Counts = BTreeMap<String, usize>;
