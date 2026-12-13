//! ZONE TOUCHES: did a band the price pushed into turn the price back or
//! let it through, by how its depth was replaced during the push?
//!
//! Definition: a visit is a run of records whose pressure names the same
//! band and side (`direction-host::pressure`). It counts once its refill
//! ratio is read: the push reached `zones.min_hold_quote`. Its reading is
//! the last one of the visit. From the start of the visit, within
//! `HORIZON_US`, the price REJECTED the band when its mid went
//! `MOVE_BPS` back past the near edge, and BROKE it when it went
//! `MOVE_BPS` past the far edge; whichever comes first; neither is OPEN.
//! A visit is to a HOT zone when the record before it named that band
//! as the ceiling (pushing up) or the floor (pushing down).
//! Hypothesis under test: a band that puts back what is taken from it
//! (refill ratio near or above one) under a strong push turns the price
//! more often than one that drains. The 3 bps and five minutes are the
//! report's own choices, stated here and not tuned.
use std::fmt::Write as _;

use v2_direction_host::{LogRecord, PressureRow};

/// Window after the start of a visit in which its outcome is read.
pub const HORIZON_US: u64 = 300_000_000;
/// Move past an edge that decides the outcome.
pub const MOVE_BPS: f64 = 3.0;

/// One tested visit and what followed it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub at_us: u64,
    pub pressure: PressureRow,
    /// The refill share the zone map held for the band, when it was hot.
    pub hot: Option<Option<f64>>,
    /// `Some(true)` rejected, `Some(false)` broke, `None` open.
    pub rejected: Option<bool>,
}

fn same_band(a: &PressureRow, b: &PressureRow) -> bool {
    a.from == b.from && (a.low_price - b.low_price).abs() <= 1e-9 * a.low_price
}

/// Whether `record` named the band of `pressure` as the zone it pushes into.
fn hot(record: &LogRecord, pressure: &PressureRow) -> Option<Option<f64>> {
    let mid = record.reference_price?;
    let (zone, sign) = if pressure.from > 0 {
        (record.ceiling?, 1.0)
    } else {
        (record.floor?, -1.0)
    };
    let level = mid * (1.0 + sign * zone.distance_bps / 10_000.0);
    let slack = pressure.low_price * 1e-5;
    let inside = level >= pressure.low_price - slack && level <= pressure.high_price + slack;
    inside.then_some(zone.refill_share)
}

fn outcome(records: &[LogRecord], start_us: u64, pressure: &PressureRow) -> Option<bool> {
    let step = MOVE_BPS / 10_000.0;
    let sign = pressure.from as f64;
    let (near, far) = if sign > 0.0 {
        (pressure.low_price, pressure.high_price)
    } else {
        (pressure.high_price, pressure.low_price)
    };
    let after = records.iter().filter(|record| {
        record.instant_us >= start_us && record.instant_us <= start_us + HORIZON_US
    });
    for mid in after.filter_map(|record| record.reference_price) {
        if sign * (mid - far) > step * far {
            return Some(false);
        }
        if sign * (near - mid) > step * near {
            return Some(true);
        }
    }
    None
}

/// The tested visits of `records`, in time order.
#[must_use]
pub fn touches(records: &[LogRecord]) -> Vec<Touch> {
    let mut found = Vec::new();
    let mut index = 0;
    while index < records.len() {
        let Some(first) = records[index].pressure else {
            index += 1;
            continue;
        };
        let end = records[index..]
            .iter()
            .position(|record| !record.pressure.is_some_and(|p| same_band(&p, &first)))
            .map_or(records.len(), |offset| index + offset);
        let visit = &records[index..end];
        let tested = visit
            .iter()
            .rev()
            .find_map(|record| record.pressure.filter(|p| p.refill_ratio.is_some()));
        if let Some(pressure) = tested {
            let start_us = visit[0].instant_us.saturating_sub(first.elapsed_us);
            found.push(Touch {
                at_us: start_us,
                pressure,
                hot: index
                    .checked_sub(1)
                    .and_then(|before| hot(&records[before], &pressure)),
                rejected: outcome(records, start_us, &pressure),
            });
        }
        index = end;
    }
    found
}

fn line(out: &mut String, name: &str, touches: &[&Touch]) {
    let decided: Vec<bool> = touches.iter().filter_map(|touch| touch.rejected).collect();
    let rejected = decided.iter().filter(|rejected| **rejected).count();
    let share = |count: usize| {
        if decided.is_empty() {
            "-".to_owned()
        } else {
            format!("{:.0} %", 100.0 * count as f64 / decided.len() as f64)
        }
    };
    let _ = writeln!(
        out,
        "{name:<44} n={:<5} decided={:<5} rejected={:<6} broke={}",
        touches.len(),
        decided.len(),
        share(rejected),
        share(decided.len() - rejected)
    );
}

/// The ZONE TOUCHES table of `records`.
#[must_use]
pub fn touch_section(records: &[LogRecord]) -> String {
    let all = touches(records);
    let mut out = format!(
        "\n== ZONE TOUCHES ==\nTested visits; outcome {MOVE_BPS} bps past an edge within {} min.\n",
        HORIZON_US / 60_000_000
    );
    let pick = |keep: &dyn Fn(&Touch) -> bool| all.iter().filter(|t| keep(t)).collect::<Vec<_>>();
    let ratio = |touch: &Touch| touch.pressure.refill_ratio.unwrap_or(f64::NAN);
    let mut rates: Vec<f64> = all.iter().map(|touch| touch.pressure.push_rate).collect();
    rates.sort_by(f64::total_cmp);
    let strong = rates
        .get(rates.len() * 2 / 3)
        .copied()
        .unwrap_or(f64::INFINITY);
    line(&mut out, "all tested visits", &pick(&|_| true));
    line(
        &mut out,
        "refill ratio < 0 (orders pulled)",
        &pick(&|t| ratio(t) < 0.0),
    );
    line(
        &mut out,
        "refill ratio 0..0.5 (drains)",
        &pick(&|t| (0.0..0.5).contains(&ratio(t))),
    );
    line(
        &mut out,
        "refill ratio 0.5..1",
        &pick(&|t| (0.5..1.0).contains(&ratio(t))),
    );
    line(
        &mut out,
        "refill ratio >= 1 (absorbs)",
        &pick(&|t| ratio(t) >= 1.0),
    );
    let _ = writeln!(
        out,
        "strong push: top third of push rates, >= {strong:.0} quote/s"
    );
    line(
        &mut out,
        "strong push, refill ratio >= 0.8",
        &pick(&|t| t.pressure.push_rate >= strong && ratio(t) >= 0.8),
    );
    line(
        &mut out,
        "strong push, refill ratio < 0.8",
        &pick(&|t| t.pressure.push_rate >= strong && ratio(t) < 0.8),
    );
    line(&mut out, "hot zone", &pick(&|t| t.hot.is_some()));
    line(
        &mut out,
        "hot zone, remembered refill share >= 0.8",
        &pick(&|t| t.hot.flatten().is_some_and(|s| s >= 0.8)),
    );
    line(
        &mut out,
        "hot zone, remembered refill share < 0.5",
        &pick(&|t| t.hot.flatten().is_some_and(|s| s < 0.5)),
    );
    line(&mut out, "other bands", &pick(&|t| t.hot.is_none()));
    out
}

#[cfg(test)]
#[path = "touches_spec.rs"]
mod spec;
