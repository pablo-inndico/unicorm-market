//! The push on the visited zone and how zones met their pushes, as the
//! run recorded them.
//!
//! The pressure is read from the `live/pressure` object of `status.json`;
//! the tested visits are those `v2_flow_report::touches` finds in the
//! direction records already read for the chart. Nothing here measures
//! the market: it maps recorded values to display lines.
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;
use v2_direction_host::{LogRecord, PressureRow};

use crate::decision_board::DecisionBoard;

/// Rejected and decided visits of one refill group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub rejected: usize,
    pub decided: usize,
}

/// The tested visits by how much of what was taken the zone put back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touches {
    pub tested: usize,
    /// Refill ratio at least 1: the zone put back all it lost.
    pub absorbs: Group,
    /// Refill ratio from 0.5 to 1.
    pub partly: Group,
    /// Refill ratio below 0.5, pulled orders included.
    pub drains: Group,
}

impl Touches {
    /// The tested visits of `records`.
    #[must_use]
    pub fn of(records: &[LogRecord]) -> Self {
        let mut touches = Self::default();
        for touch in v2_flow_report::touches(records) {
            touches.tested += 1;
            let Some(rejected) = touch.rejected else {
                continue;
            };
            let ratio = touch.pressure.refill_ratio.unwrap_or(0.0);
            let group = if ratio >= 1.0 {
                &mut touches.absorbs
            } else if ratio >= 0.5 {
                &mut touches.partly
            } else {
                &mut touches.drains
            };
            group.decided += 1;
            group.rejected += usize::from(rejected);
        }
        touches
    }
}

/// The recorded pressure of `status`, a parsed `status.json`.
#[must_use]
pub fn pressure(status: &Value) -> Option<PressureRow> {
    let read = |name: &str| status.pointer(&format!("/live/pressure/{name}"));
    let real = |name: &str| read(name).and_then(Value::as_f64);
    Some(PressureRow {
        low_price: real("low_price")?,
        high_price: real("high_price")?,
        from: read("from").and_then(Value::as_i64)?,
        elapsed_us: read("elapsed_us").and_then(Value::as_u64)?,
        pushed_quote: real("pushed_quote")?,
        push_rate: real("push_rate")?,
        depth_quote: real("depth_quote"),
        refill_ratio: real("refill_ratio"),
    })
}

/// Thousands as `k` and millions as `M`.
fn quote(value: f64) -> String {
    if value.abs() >= 1e6 {
        format!("{:.2} M", value / 1e6)
    } else {
        format!("{:.0} k", value / 1e3)
    }
}

fn refill(ratio: Option<f64>) -> String {
    match ratio {
        None => "refill not read yet (push below the test size)".to_owned(),
        Some(r) if r >= 1.0 => format!("refill {r:.2}: puts back all it loses"),
        Some(r) if r >= 0.5 => format!("refill {r:.2}: puts back part"),
        Some(r) if r >= 0.0 => format!("refill {r:.2}: drains"),
        Some(r) => format!("refill {r:.2}: orders pulled"),
    }
}

fn group(name: &str, group: Group) -> String {
    if group.decided == 0 {
        format!("{name} -")
    } else {
        format!("{name} {}/{} turned", group.rejected, group.decided)
    }
}

/// The recorded volume ratio in words.
fn volume(ratio: Option<f64>) -> String {
    ratio.map_or_else(
        || "not read yet (warming up)".to_owned(),
        |r| {
            let word = if r < 0.7 {
                "low"
            } else if r > 1.5 {
                "high"
            } else {
                "normal"
            };
            format!("last 10 min traded {r:.2}× the usual level of the day · {word}")
        },
    )
}

/// The pressure and touch lines of the decision panel.
#[must_use]
pub fn lines(board: &DecisionBoard, label: fn(&str) -> Span<'static>) -> Vec<Line<'static>> {
    let gray = |text: String| Span::styled(text, Style::default().fg(Color::Gray));
    let mut lines = vec![Line::from(vec![
        label("Volume"),
        Span::raw(volume(board.volume_ratio)),
    ])];
    match board.pressure {
        None => lines.push(Line::from(vec![
            label("Pressure"),
            Span::raw("price is not pushing into a band"),
        ])),
        Some(p) => {
            lines.push(Line::from(vec![
                label("Pressure"),
                Span::raw(format!(
                    "{} into {:.1}–{:.1} · {} s · {} USDT at {} USDT/s",
                    if p.from > 0 {
                        "buyers up"
                    } else {
                        "sellers down"
                    },
                    p.low_price,
                    p.high_price,
                    p.elapsed_us / 1_000_000,
                    quote(p.pushed_quote),
                    quote(p.push_rate),
                )),
            ]));
            lines.push(Line::from(vec![
                label(""),
                Span::raw(format!(
                    "depth hit {} USDT · {}",
                    p.depth_quote.map_or_else(|| "-".to_owned(), quote),
                    refill(p.refill_ratio)
                )),
            ]));
        }
    }
    let t = board.touches;
    lines.push(Line::from(vec![
        label("Touches"),
        gray(format!(
            "{} tested · turned = 3 bps back past the near edge within 5 min",
            t.tested
        )),
    ]));
    lines.push(Line::from(vec![
        label(""),
        gray(format!(
            "{} · {} · {}",
            group("all back", t.absorbs),
            group("part back", t.partly),
            group("drained", t.drains)
        )),
    ]));
    lines
}

#[cfg(test)]
#[path = "decision_pressure_spec.rs"]
mod spec;
