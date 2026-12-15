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
//! - `plan`: the active position, with every cost.
pub mod forecast;
pub mod plan;
pub mod rule;
pub mod windows;

/// Minutes of each window read.
pub const WINDOWS: [usize; 19] = [
    1, 2, 5, 10, 20, 30, 60, 90, 120, 150, 180, 240, 270, 300, 330, 360, 390, 720, 1_440,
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
