//! The chain log records as display counts and trade rows.
use v2_execution_store::FlowRow;

use super::{DecisionBoard, Tally, TradeRow};

fn add(tally: &mut Tally, word: &str) {
    match tally.iter_mut().find(|(seen, _)| seen == word) {
        Some((_, count)) => *count += 1,
        None => tally.push((word.to_owned(), 1)),
    }
}

/// The value of `key` in a `key=value;...` detail.
fn field(detail: &str, key: &str) -> Option<String> {
    detail.split(';').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then(|| value.to_owned())
    })
}

fn float(detail: &str, key: &str) -> Option<f64> {
    field(detail, key)?.parse().ok()
}

impl DecisionBoard {
    /// The board with the records of the chain log, oldest first.
    #[must_use]
    pub fn with_rows(mut self, rows: &[FlowRow]) -> Self {
        for row in rows {
            match row.kind.as_str() {
                "candidate" => {
                    let tally = if row.source == "fusion" {
                        &mut self.fusion
                    } else {
                        &mut self.clock
                    };
                    add(tally, &row.verdict);
                    if row.source == "fusion" {
                        add(
                            &mut self.channel,
                            &field(&row.detail, "channel").unwrap_or_else(|| "none".into()),
                        );
                    }
                    if let Some(mid) = float(&row.detail, "mid") {
                        self.last_mid = Some((mid, row.at_us));
                    }
                }
                "resolved" => {
                    let tally = if row.source == "clock" {
                        &mut self.clock_paths
                    } else {
                        &mut self.fusion_paths
                    };
                    add(tally, &row.verdict);
                }
                "trade" => {
                    // The newest fusion candidate at or before the open.
                    let candidate = rows.iter().rev().find(|seen| {
                        seen.kind == "candidate"
                            && seen.source == "fusion"
                            && seen.at_us <= row.at_us
                            && seen.side == row.side
                    });
                    let barrier = |key| candidate.and_then(|seen| float(&seen.detail, key));
                    let trade = TradeRow {
                        opened_at_us: row.at_us,
                        side: row.side.clone(),
                        exit: row.verdict.clone(),
                        entry_leg: field(&row.detail, "entry").unwrap_or_else(|| "taker".into()),
                        quantity: float(&row.detail, "quantity").unwrap_or(0.0),
                        entry_price: float(&row.detail, "entry_price").unwrap_or(0.0),
                        exit_price: float(&row.detail, "exit_price").unwrap_or(0.0),
                        target_bps: barrier("target_bps"),
                        stop_bps: barrier("stop_bps"),
                        cost_quote: float(&row.detail, "cost_quote").unwrap_or(0.0),
                        net_quote: float(&row.detail, "net_quote").unwrap_or(0.0),
                    };
                    self.closed_net_quote += trade.net_quote;
                    self.trades.push(trade);
                }
                _ => {}
            }
        }
        for tally in [
            &mut self.fusion,
            &mut self.clock,
            &mut self.channel,
            &mut self.fusion_paths,
            &mut self.clock_paths,
        ] {
            tally.sort_by(|a, b| b.1.cmp(&a.1));
        }
        self
    }
}
