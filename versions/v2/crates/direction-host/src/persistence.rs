//! Whether a move is spread over a slow window or concentrated in a part
//! of it.
//!
//! Definition: the window is cut in `K = ladder.persistence_parts` equal
//! parts on the grid. With `m_0..m_K` the midpoints at their ends,
//! `R = ln(m_K / m_0)` is the move of the window and `r_k = ln(m_k /
//! m_{k-1})` the move of part `k`. Part `k` carries the move when `r_k`
//! has the sign of `R` and `|r_k| >= phi x |R| / K`, with `phi =
//! ladder.persistence_min_share`. The move is spread when at least
//! `ladder.persistence_min_parts` parts carry it.
//!
//! Rationale: a net change read over a long window cannot tell a move
//! that lasted the window from one that happened at its end. The second
//! is a short-horizon fact seen through a long window and must not speak
//! for the long horizon. The rule and its three values are hypotheses of
//! this host, to be validated on the scoreboard.
use v2_operation_settings::LadderSettings;

use crate::grid::Grid;

/// Whether the move of the midpoint over the `window_us` ending at
/// `now_us` is spread over the window. `false` while the grid does not
/// cover the window or a midpoint is missing: nothing is confirmed.
pub(crate) fn spread_over(
    grid: &Grid,
    now_us: u64,
    window_us: u64,
    ladder: &LadderSettings,
) -> bool {
    let parts = ladder.persistence_parts;
    let Some(series) = grid.series(now_us, window_us, parts) else {
        return false;
    };
    let mids: Option<Vec<f64>> = series.iter().map(|sample| Some(sample.book?.mid)).collect();
    let Some(mids) = mids.filter(|mids| mids.iter().all(|mid| *mid > 0.0)) else {
        return false;
    };
    let (Some(first), Some(last)) = (mids.first(), mids.last()) else {
        return false;
    };
    let whole = (last / first).ln();
    let even_share = whole.abs() / parts as f64;
    let carries = |ends: &&[f64]| {
        let part = (ends[1] / ends[0]).ln();
        part * whole > 0.0 && part.abs() >= ladder.persistence_min_share * even_share
    };
    whole != 0.0 && mids.windows(2).filter(carries).count() >= ladder.persistence_min_parts
}
