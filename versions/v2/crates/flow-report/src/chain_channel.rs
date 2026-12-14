//! The local channel in the chain log: fusion candidates by what they
//! were to the channel, how they entered and whether the moment was hot,
//! and the closed trades by entry leg.
use std::collections::BTreeMap;
use std::fmt::Write as _;

use v2_execution_store::FlowRow;

use crate::chain::number;

/// The text value written as `key=` in a row detail.
fn word<'a>(detail: &'a str, key: &str) -> Option<&'a str> {
    detail.split(';').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then_some(value)
    })
}

/// Fusion candidate rows counted by channel role, entry, moment and
/// verdict. A maker rebound has two rows: `Resting` when it is placed and
/// its end (opened, vetoed, not filled...) when it is traded through or
/// times out. Rows written before the channel existed are left out.
#[must_use]
pub fn channel_candidates(rows: &[FlowRow]) -> String {
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for row in rows
        .iter()
        .filter(|row| row.kind == "candidate" && row.source == "fusion")
    {
        let Some(role) = word(&row.detail, "channel") else {
            continue;
        };
        let entry = word(&row.detail, "entry").unwrap_or("unknown");
        let moment = if word(&row.detail, "hot") == Some("1") {
            "hot"
        } else {
            "calm"
        };
        let key = format!("{role}/{entry}/{moment}");
        *counts.entry((key, row.verdict.clone())).or_default() += 1;
    }
    if counts.is_empty() {
        return "no fusion candidate with a channel reading\n".to_owned();
    }
    let mut out = String::from("channel/entry/moment       verdict           rows\n");
    for ((key, verdict), count) in counts {
        let _ = writeln!(out, "{key:<26} {verdict:<16}  {count}");
    }
    out
}

/// Closed trades by entry leg: count, net quote and mean net bps.
#[must_use]
pub fn trades_by_entry(rows: &[FlowRow]) -> String {
    let mut sums: BTreeMap<&str, (usize, f64, f64)> = BTreeMap::new();
    for row in rows.iter().filter(|row| row.kind == "trade") {
        let entry = word(&row.detail, "entry").unwrap_or("unknown");
        let net = number(&row.detail, "net_quote").unwrap_or(0.0);
        let bps = number(&row.detail, "net_bps").unwrap_or(0.0);
        let sum = sums.entry(entry).or_default();
        *sum = (sum.0 + 1, sum.1 + net, sum.2 + bps);
    }
    if sums.is_empty() {
        return "no closed trade yet\n".to_owned();
    }
    let mut out = String::from("entry   trades  net_quote  mean_net_bps\n");
    for (entry, (count, net, bps)) in sums {
        let mean = bps / count as f64;
        let _ = writeln!(out, "{entry:<6}  {count:>6}  {net:>+9.2}  {mean:>+12.2}");
    }
    out
}

#[cfg(test)]
mod spec {
    use super::*;

    fn row(kind: &str, source: &str, verdict: &str, detail: &str) -> FlowRow {
        FlowRow {
            at_us: 1,
            kind: kind.to_owned(),
            source: source.to_owned(),
            side: "long".to_owned(),
            verdict: verdict.to_owned(),
            rules: String::new(),
            detail: detail.to_owned(),
            settings_fingerprint: 0,
        }
    }

    #[test]
    fn candidates_are_counted_by_channel_entry_and_moment() {
        let rows = [
            row(
                "candidate",
                "fusion",
                "Resting",
                "mid=1;channel=rebound;entry=maker;hot=0",
            ),
            row(
                "candidate",
                "fusion",
                "Opened",
                "mid=1;channel=rebound;entry=maker;hot=0",
            ),
            row(
                "candidate",
                "fusion",
                "Opened",
                "mid=1;channel=none;entry=taker;hot=1",
            ),
            row("candidate", "clock", "Observed", "mid=1"),
            row("candidate", "fusion", "Opened", "mid=1"),
        ];
        let text = channel_candidates(&rows);
        assert!(
            text.contains("rebound/maker/calm         Resting           1"),
            "{text}"
        );
        assert!(
            text.contains("rebound/maker/calm         Opened            1"),
            "{text}"
        );
        assert!(
            text.contains("none/taker/hot             Opened            1"),
            "{text}"
        );
        assert_eq!(text.lines().count(), 4);
    }

    #[test]
    fn trades_are_summed_by_entry_leg() {
        let rows = [
            row(
                "trade",
                "fusion",
                "Target",
                "net_quote=2;net_bps=6;entry=maker",
            ),
            row(
                "trade",
                "fusion",
                "Stop",
                "net_quote=-4;net_bps=-12;entry=maker",
            ),
            row(
                "trade",
                "fusion",
                "Target",
                "net_quote=1;net_bps=3;entry=taker",
            ),
        ];
        let text = trades_by_entry(&rows);
        assert!(
            text.contains("maker        2      -2.00         -3.00"),
            "{text}"
        );
        assert!(
            text.contains("taker        1      +1.00         +3.00"),
            "{text}"
        );
    }
}
