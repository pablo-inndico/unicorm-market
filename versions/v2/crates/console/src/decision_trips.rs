//! The shadow positions of the last hour as lines from entry to exit.
//!
//! A closed position (`kind=position`, verdict `Closed`) is a line from
//! its recorded entry (`opened_at_us`, `entry_mid`) to its exit (the row's
//! time and `mid`), a gain when `result_bps` is above zero. The position
//! still open is a line from its `Opened` row to the newest price.
use v2_execution_store::FlowRow;

/// One shadow position as a line, in (minutes before the newest record,
/// price).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trip {
    pub from: (f64, f64),
    pub to: (f64, f64),
    /// `Some(true)` a gain, `Some(false)` a loss, `None` still open.
    pub gain: Option<bool>,
}

fn field(detail: &str, key: &str) -> Option<f64> {
    detail
        .split(';')
        .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
        .and_then(|value| value.parse().ok())
}

fn minutes(at_us: u64, newest_us: u64) -> f64 {
    -((newest_us.saturating_sub(at_us)) as f64) / 60_000_000.0
}

/// The positions of `rows` that reach into `[since_us, newest_us]`; an
/// open one ends at `last_price`.
#[must_use]
pub fn trips(
    rows: &[FlowRow],
    since_us: u64,
    newest_us: u64,
    last_price: Option<f64>,
) -> Vec<Trip> {
    let mut trips = Vec::new();
    let mut open: Option<(u64, f64)> = None;
    let positions = rows
        .iter()
        .filter(|row| row.kind == "position" && row.at_us <= newest_us);
    for row in positions {
        match row.verdict.as_str() {
            "Opened" => open = field(&row.detail, "mid").map(|mid| (row.at_us, mid)),
            "Closed" => {
                open = None;
                let entry = field(&row.detail, "opened_at_us").zip(field(&row.detail, "entry_mid"));
                let (Some((opened, entry_mid)), Some(exit)) = (entry, field(&row.detail, "mid"))
                else {
                    continue;
                };
                if row.at_us < since_us {
                    continue;
                }
                trips.push(Trip {
                    from: (minutes(opened as u64, newest_us), entry_mid),
                    to: (minutes(row.at_us, newest_us), exit),
                    gain: field(&row.detail, "result_bps").map(|bps| bps > 0.0),
                });
            }
            _ => {}
        }
    }
    if let (Some((opened, entry_mid)), Some(price)) = (open, last_price) {
        trips.push(Trip {
            from: (minutes(opened, newest_us), entry_mid),
            to: (0.0, price),
            gain: None,
        });
    }
    trips
}

#[cfg(test)]
mod spec {
    use super::{Trip, trips};
    use v2_execution_store::FlowRow;

    fn row(at_us: u64, verdict: &str, detail: &str) -> FlowRow {
        FlowRow {
            at_us,
            kind: "position".into(),
            source: "supervisor".into(),
            side: "long".into(),
            verdict: verdict.into(),
            rules: String::new(),
            settings_fingerprint: 7,
            detail: detail.into(),
        }
    }

    #[test]
    fn closed_positions_are_lines_and_the_open_one_reaches_now() {
        const MIN: u64 = 60_000_000;
        let rows = [
            row(10 * MIN, "Opened", "mid=100;stop_bps=30"),
            row(
                14 * MIN,
                "Closed",
                "mid=101;entry_mid=100;opened_at_us=600000000;result_bps=99",
            ),
            row(15 * MIN, "Opened", "mid=101;stop_bps=30"),
        ];
        let drawn = trips(&rows, 0, 20 * MIN, Some(99.0));
        assert_eq!(
            drawn,
            vec![
                Trip {
                    from: (-10.0, 100.0),
                    to: (-6.0, 101.0),
                    gain: Some(true)
                },
                Trip {
                    from: (-5.0, 101.0),
                    to: (0.0, 99.0),
                    gain: None
                },
            ]
        );
    }
}
