//! The replay written for the operator: one table row per position and
//! the totals per day, in USDT; + profit, − loss.
use std::fmt::Write as _;

use v2_entry_flow::Direction;

use crate::position::Closed;
use crate::rows::day_of;

fn clock(at_us: u64) -> String {
    let s = (at_us / 1_000_000 + 3_600) % 86_400;
    format!("{:02}:{:02}:{:02}", s / 3_600, s / 60 % 60, s % 60)
}

fn date(day: i64) -> String {
    // Days since 1970-01-01 to a calendar date (Hinnant's civil_from_days).
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{m:02}-{d:02}")
}

/// Totals per Madrid day: positions, wins, gross, fees, net.
#[must_use]
pub fn per_day(closed: &[Closed]) -> Vec<(i64, usize, usize, f64, f64, f64)> {
    let mut out: Vec<(i64, usize, usize, f64, f64, f64)> = Vec::new();
    for p in closed {
        let day = day_of(p.opened_us);
        if out.last().is_none_or(|row| row.0 != day) {
            out.push((day, 0, 0, 0.0, 0.0, 0.0));
        }
        let row = out.last_mut().expect("pushed");
        row.1 += 1;
        row.2 += usize::from(p.net() > 0.0);
        row.3 += p.gross;
        row.4 += p.fees;
        row.5 += p.net();
    }
    out
}

/// A markdown section for one lane.
#[must_use]
pub fn section(title: &str, closed: &[Closed]) -> String {
    let mut text = format!(
        "## {title}\n\n| Day | Positions | Wins | Gross $ | Fees $ | Net $ |\n|---|---|---|---|---|---|\n"
    );
    let mut total = (0, 0, 0.0, 0.0, 0.0);
    for (day, n, wins, gross, fees, net) in per_day(closed) {
        let _ = writeln!(
            text,
            "| {} | {n} | {wins} | {gross:+.2} | {fees:.2} | {net:+.2} |",
            date(day)
        );
        total = (
            total.0 + n,
            total.1 + wins,
            total.2 + gross,
            total.3 + fees,
            total.4 + net,
        );
    }
    let _ = writeln!(
        text,
        "| **All** | {} | {} | {:+.2} | {:.2} | {:+.2} |\n\n| # | Day | Side | Open | Close | Minutes | Changes | Peak $ | Entry | Exit | Gross $ | Fees $ | Net $ | Closed by |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|",
        total.0, total.1, total.2, total.3, total.4
    );
    for (i, p) in closed.iter().enumerate() {
        let side = if p.side == Direction::Up {
            "long"
        } else {
            "short"
        };
        let _ = writeln!(
            text,
            "| {} | {} | {side} | {} | {} | {:.1} | {} | {:.0} | {:.2} | {:.2} | {:+.2} | {:.2} | {:+.2} | {} |",
            i + 1,
            date(day_of(p.opened_us)),
            clock(p.opened_us),
            clock(p.closed_us),
            (p.closed_us - p.opened_us) as f64 / 6e7,
            p.changes,
            p.peak_quote,
            p.entry_mid,
            p.exit_mid,
            p.gross,
            p.fees,
            p.net(),
            p.how
        );
    }
    text
}

#[cfg(test)]
mod spec {
    use super::date;

    #[test]
    fn days_print_as_calendar_dates() {
        assert_eq!(date(20_801), "12-14");
        assert_eq!(date(0), "01-01");
    }
}
