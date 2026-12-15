//! A position that knows its target and how long it should take, read
//! from every window at once. RESEARCH ONLY, over public one-minute
//! candles: nothing here runs in the runtime.
//!
//! Idea (operator, 2026-12-15): long windows give the whole trend, short
//! ones the precise moment; each entry states where it should go and by
//! when, and is managed against that plan instead of against the next
//! second's reading.
//!
//! - `windows`: trend, place in the range, flow and its absorption at the
//!   edges, for each window of `WINDOWS`, and traded-volume levels;
//! - `forecast`: one ridge model per horizon of `HORIZONS`, fitted only on
//!   earlier months;
//! - `rule`: the long windows decide and the short ones time, unfitted;
//! - `channel`: the channel of each range and what trading it paid;
//! - `hypothesis`: a position chosen and managed by those channels;
//! - `curve`: the chance of reaching a move before its stop, per horizon;
//! - `live`: a position that plans again every minute over that curve;
//! - `patient`: the same, its point fixed and watched at its own scale;
//! - `plan`: the active position, with every cost.
pub mod calibration;
pub mod channel;
pub mod curve;
pub mod forecast;
pub mod hypothesis;
pub mod live;
pub mod patient;
pub mod plan;
pub mod rule;
pub mod windows;

/// Minutes of each window read.
pub const WINDOWS: [usize; 22] = [
    1, 2, 5, 10, 20, 30, 60, 90, 120, 150, 180, 240, 270, 300, 330, 360, 390, 480, 600, 720, 1_440,
    2_880,
];
/// Minutes ahead a plan may aim at.
pub const HORIZONS: [usize; 9] = [10, 20, 30, 60, 90, 120, 180, 240, 390];

/// One closed minute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Minute {
    pub open_ms: u64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub quote: f64,
    /// Taker buy share of the volume, 0..1.
    pub buy_share: f64,
}

fn rows(path: &str) -> std::io::Result<Vec<Vec<f64>>> {
    Ok(std::fs::read_to_string(path)?
        .lines()
        .map(|l| l.split(',').filter_map(|x| x.parse().ok()).collect())
        .collect())
}

/// Reads `open_ms,o,h,l,c,base,quote,taker_buy_base` rows.
///
/// # Errors
/// When the file cannot be read.
pub fn minutes(path: &str) -> std::io::Result<Vec<Minute>> {
    Ok(rows(path)?
        .into_iter()
        .filter(|f| f.len() == 8)
        .map(|f| Minute {
            open_ms: f[0] as u64,
            open: f[1],
            high: f[2],
            low: f[3],
            close: f[4],
            quote: f[6],
            buy_share: if f[5] > 0.0 { f[7] / f[5] } else { 0.5 },
        })
        .collect())
}

/// Reads `time_ms,rate` rows into the rate settled at each minute's open.
///
/// # Errors
/// When the file cannot be read.
pub fn funding(path: &str, minutes: &[Minute]) -> std::io::Result<Vec<f64>> {
    let mut out = vec![0.0; minutes.len()];
    let from = minutes.first().map_or(0, |m| m.open_ms);
    for rate in rows(path)?.into_iter().filter(|r| r.len() == 2) {
        let at = (rate[0] as u64).saturating_sub(from) / 60_000;
        if let Some(cell) = out.get_mut(at as usize) {
            *cell = rate[1];
        }
    }
    Ok(out)
}
