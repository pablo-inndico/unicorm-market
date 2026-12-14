//! The five tables of the chain section.
use std::collections::BTreeMap;
use std::fmt::Write as _;

use v2_execution_store::FlowRow;

use super::{Counts, Ends, REWARD_RISK_BANDS, number};

#[path = "chain_routes.rs"]
mod routes;
pub(super) use routes::styles;

fn of<'a>(rows: &'a [FlowRow], kind: &'a str) -> impl Iterator<Item = &'a FlowRow> {
    rows.iter().filter(move |row| row.kind == kind)
}

/// Sources in the order they are printed.
const SOURCES: [&str; 2] = ["fusion", "clock"];

pub(super) fn verdicts(rows: &[FlowRow]) -> String {
    let mut out = String::new();
    for source in SOURCES {
        // In the order each verdict first appears in the log.
        let mut order: Vec<&str> = Vec::new();
        let mut counts = Counts::new();
        for row in of(rows, "candidate").filter(|row| row.source == source) {
            if !order.contains(&row.verdict.as_str()) {
                order.push(&row.verdict);
            }
            *counts.entry(row.verdict.clone()).or_default() += 1;
        }
        for verdict in order {
            let _ = writeln!(out, "{source:<6}  {verdict:<16}  {}", counts[verdict]);
        }
    }
    out
}

pub(super) fn rules(rows: &[FlowRow]) -> String {
    let mut order: Vec<&str> = Vec::new();
    let mut counts = Counts::new();
    let named = of(rows, "candidate").flat_map(|row| row.rules.split(','));
    for rule in named.filter(|rule| !rule.is_empty()) {
        if !order.contains(&rule) {
            order.push(rule);
        }
        *counts.entry(rule.to_owned()).or_default() += 1;
    }
    let mut out = String::new();
    for rule in order {
        let _ = writeln!(out, "{rule:<10}  {}", counts[rule]);
    }
    if out.is_empty() {
        out.push_str("none\n");
    }
    out
}

/// Target and stop of every candidate that has barriers, with its ratio,
/// by source, opening instant and side.
type PathKey<'a> = (&'a str, u64, &'a str);

fn path_key(row: &FlowRow) -> PathKey<'_> {
    (&row.source, row.at_us, &row.side)
}

type Placed<'a> = BTreeMap<PathKey<'a>, (f64, f64, Option<f64>)>;

fn placed<'a>(rows: &'a [FlowRow], ratio_key: &str) -> Placed<'a> {
    let barriers = |row: &FlowRow| {
        let target = number(&row.detail, "target_bps")?;
        let stop = number(&row.detail, "stop_bps")?;
        Some((target, stop, number(&row.detail, ratio_key)))
    };
    of(rows, "candidate")
        .filter_map(|row| Some((path_key(row), barriers(row)?)))
        .collect()
}

fn band_label(index: usize) -> String {
    match REWARD_RISK_BANDS.get(index + 1) {
        Some(next) if index == 0 => format!("rr<{next:.1}"),
        Some(next) => format!("rr{:.1}-{next:.1}", REWARD_RISK_BANDS[index]),
        None => format!("rr>={:.1}", REWARD_RISK_BANDS[index]),
    }
}

pub(super) fn bands(rows: &[FlowRow]) -> String {
    let mut out = String::new();
    for (label, key) in [
        ("route-net", "route_net_reward_risk"),
        ("legacy fee-only", "reward_risk"),
    ] {
        let table = bands_for(rows, key);
        if !table.is_empty() {
            let _ = writeln!(out, "{label}");
            out.push_str(&table);
        }
    }
    out
}

fn bands_for(rows: &[FlowRow], key: &str) -> String {
    let placed = placed(rows, key);
    let ended: BTreeMap<_, _> = of(rows, "resolved")
        .map(|row| (path_key(row), row))
        .collect();
    let band_of = |ratio: f64| {
        REWARD_RISK_BANDS[1..]
            .iter()
            .take_while(|floor| ratio >= **floor)
            .count()
    };
    let mut out = String::new();
    for source in SOURCES {
        let mut groups = [(0_usize, Ends::default()); 4];
        for (key, (target, stop, ratio)) in placed.iter().filter(|(key, _)| key.0 == source) {
            let Some(band) = ratio.map(band_of) else {
                continue;
            };
            groups[band].0 += 1;
            if let Some(row) = ended.get(key) {
                groups[band]
                    .1
                    .add(&row.verdict, &row.detail, Some(*target), Some(*stop));
            }
        }
        for (index, (candidates, ends)) in groups.iter().enumerate() {
            if *candidates > 0 {
                let label = band_label(index);
                let _ = writeln!(
                    out,
                    "{source:<6}  {label:<10}  candidates={candidates} {}",
                    ends.text()
                );
            }
        }
    }
    out
}

const COST_FIELDS: [&str; 7] = [
    "gross_quote",
    "entry_fee_quote",
    "exit_fee_quote",
    "half_spread_quote",
    "impact_quote",
    "funding_quote",
    "net_quote",
];

pub(super) fn plans(rows: &[FlowRow]) -> String {
    let mut out = String::new();
    for row in of(rows, "candidate") {
        let Some(ratio) = number(&row.detail, "route_net_reward_risk") else {
            if number(&row.detail, "target_bps").is_some()
                && number(&row.detail, "reward_risk").is_none()
            {
                let _ = writeln!(
                    out,
                    "{} {} {} route_net_reward_risk=unavailable verdict={}",
                    row.at_us, row.source, row.side, row.verdict
                );
            }
            continue;
        };
        let _ = writeln!(
            out,
            "{} {} {} route_net_reward_risk={ratio}",
            row.at_us, row.source, row.side
        );
        for route in ["target", "stop"] {
            out.push_str(route);
            for field in COST_FIELDS {
                let value = number(&row.detail, &format!("{route}_{field}"))
                    .map_or_else(|| "unavailable".into(), |n| n.to_string());
                let _ = write!(out, " {field}={value}");
            }
            out.push('\n');
        }
    }
    out
}

pub(super) fn trades(rows: &[FlowRow]) -> String {
    let mut out = String::from("opened_at_us  closed_at_us  side  exit\n");
    let (mut count, mut gross_sum, mut net_sum) = (0_usize, 0.0_f64, 0.0_f64);
    for row in of(rows, "trade") {
        let read = |key: &str| number(&row.detail, key).unwrap_or(f64::NAN);
        let (gross, net) = (read("gross_quote"), read("net_quote"));
        let notional = read("entry_price") * read("quantity");
        count += 1;
        gross_sum += gross;
        net_sum += net;
        let _ = writeln!(
            out,
            "{}  {}  {}  {}  quantity={} entry={} exit={} gross_quote={gross:+.2} \
             net_quote={net:+.2} gross_bps={:+.2} net_bps={:+.2} entry_fee_quote={} exit_fee_quote={} half_spread_quote={} impact_quote={}",
            row.at_us,
            read("closed_at_us"),
            row.side,
            row.verdict,
            read("quantity"),
            read("entry_price"),
            read("exit_price"),
            gross / notional * 10_000.0,
            read("net_bps"),
            read("entry_fee_quote"),
            read("exit_fee_quote"),
            read("half_spread_quote"),
            read("impact_quote"),
        );
    }
    let _ = writeln!(
        out,
        "trades={count} gross_quote={gross_sum:+.2} net_quote={net_sum:+.2}"
    );
    out
}
