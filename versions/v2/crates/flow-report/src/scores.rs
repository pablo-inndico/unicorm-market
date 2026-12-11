//! Scorecards as lines of text.
use std::fmt::Write as _;

use v2_direction_host::{SHARE_BANDS, ScoreTables};
use v2_entry_signals::{HorizonScore, Scorecard};

fn cell(score: &HorizonScore) -> String {
    let percent =
        |value: Option<f64>| value.map_or("-".to_owned(), |v| format!("{:.1}%", v * 100.0));
    let bps = |value: Option<f64>| value.map_or("-".to_owned(), |v| format!("{v:+.2}"));
    format!(
        "n={} hit={} mean_bps={} se_bps={}",
        score.samples(),
        percent(score.hit_rate()),
        bps(score.mean_signed_bps()),
        bps(score.standard_error_bps())
    )
}

/// One line per horizon of `card` under `label`: the stream, then the
/// clock control.
#[must_use]
pub fn score_lines(label: &str, card: &Scorecard) -> String {
    let mut out = String::new();
    let rows = card
        .horizons_us()
        .into_iter()
        .zip(card.piece().iter().zip(card.control()));
    for (horizon_us, (piece, control)) in rows {
        let minutes = horizon_us / 60_000_000;
        let _ = writeln!(
            out,
            "{label}  {minutes}m  {} | control {}",
            cell(piece),
            cell(control)
        );
    }
    out
}

/// The fusion and the three tables.
pub(crate) fn section(fusion: &Scorecard, tables: &ScoreTables) -> String {
    let mut out = score_lines("fusion", fusion);
    out.push_str("\n-- by evidence family alone (Thesis pieces) --\n");
    for (family, card) in &tables.by_family {
        out.push_str(&score_lines(family, card));
    }
    out.push_str("\n-- by share of the winning side --\n");
    for (floor, card) in SHARE_BANDS.iter().zip(&tables.by_share) {
        out.push_str(&score_lines(&format!("share>={floor}"), card));
    }
    out.push_str("\n-- by state of the move --\n");
    for (state, card) in &tables.by_move_state {
        out.push_str(&score_lines(state, card));
    }
    out
}
