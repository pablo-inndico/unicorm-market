//! One-minute bars of the midpoint with the traded volume of each minute.
//!
//! Definition: per UTC minute, the highest, lowest and last midpoint seen
//! and the aggressor-trade turnover (`sum p x q`) and volume (`sum q`).
//! Rationale: range, trend and VWAP features need hours of history; one
//! bar per minute bounds that history to 1,440 values per day and can be
//! persisted, so a restart does not lose the context.
use std::collections::VecDeque;

const MINUTE_US: u64 = 60_000_000;
/// One day of history.
const CAPACITY: usize = 1_440;

/// The midpoint and trades of one UTC minute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinuteBar {
    /// Unix time in whole minutes.
    pub minute: u64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    /// Aggressor-trade turnover in quote units.
    pub traded_quote: f64,
    /// Aggressor-trade volume in base units.
    pub traded_base: f64,
}

/// The last day of one-minute bars; the newest one is still forming.
#[derive(Clone, Debug, Default)]
pub struct MinuteBars {
    bars: VecDeque<MinuteBar>,
}

impl MinuteBars {
    /// Offers a midpoint. Returns the bar that just completed, if the
    /// minute changed, so the caller can persist it.
    pub fn push_mid(&mut self, now_us: u64, mid: f64) -> Option<MinuteBar> {
        if !(mid.is_finite() && mid > 0.0) {
            return None;
        }
        let minute = now_us / MINUTE_US;
        match self.bars.back_mut() {
            Some(bar) if bar.minute == minute => {
                bar.high = bar.high.max(mid);
                bar.low = bar.low.min(mid);
                bar.close = mid;
                None
            }
            Some(bar) if bar.minute > minute => None,
            previous => {
                let completed = previous.map(|bar| *bar);
                self.append(MinuteBar {
                    minute,
                    high: mid,
                    low: mid,
                    close: mid,
                    traded_quote: 0.0,
                    traded_base: 0.0,
                });
                completed
            }
        }
    }
    /// Adds one aggressor trade to the forming bar of its minute.
    pub fn push_trade(&mut self, now_us: u64, price: f64, quantity: f64) {
        let valid = price.is_finite() && price > 0.0 && quantity.is_finite() && quantity > 0.0;
        if let Some(bar) = self.bars.back_mut().filter(|_| valid) {
            if bar.minute == now_us / MINUTE_US {
                bar.traded_quote += price * quantity;
                bar.traded_base += quantity;
            }
        }
    }
    /// Re-adds a persisted bar, oldest first. Out-of-order bars are ignored.
    pub fn restore(&mut self, bar: MinuteBar) {
        if self.bars.back().is_none_or(|last| last.minute < bar.minute) {
            self.append(bar);
        }
    }
    fn append(&mut self, bar: MinuteBar) {
        if self.bars.len() == CAPACITY {
            self.bars.pop_front();
        }
        self.bars.push_back(bar);
    }
    /// Every bar except the one still forming, oldest first.
    pub fn completed(&self) -> impl Iterator<Item = &MinuteBar> {
        let count = self.bars.len().saturating_sub(1);
        self.bars.iter().take(count)
    }
    /// Bars of the last `minutes` up to `now_us`, oldest first; `None`
    /// unless at least the share `min_coverage` of those minutes was
    /// observed (`ContextSettings::min_coverage`).
    pub fn window(&self, now_us: u64, minutes: u64, min_coverage: f64) -> Option<Vec<MinuteBar>> {
        let now_minute = now_us / MINUTE_US;
        let first = (now_minute + 1).saturating_sub(minutes);
        let in_window = |bar: &&MinuteBar| bar.minute >= first && bar.minute <= now_minute;
        let bars: Vec<MinuteBar> = self.bars.iter().filter(in_window).copied().collect();
        (bars.len() as f64 >= minutes as f64 * min_coverage).then_some(bars)
    }
    /// Bars of the last `minutes` up to `now_us`, newest first, without
    /// allocating. The caller decides how much coverage it needs.
    pub fn recent(&self, now_us: u64, minutes: u64) -> impl Iterator<Item = &MinuteBar> {
        let now_minute = now_us / MINUTE_US;
        let first = (now_minute + 1).saturating_sub(minutes);
        self.bars
            .iter()
            .rev()
            .skip_while(move |bar| bar.minute > now_minute)
            .take_while(move |bar| bar.minute >= first)
    }
    /// Bars since the last UTC midnight, oldest first.
    pub fn today(&self, now_us: u64) -> impl Iterator<Item = &MinuteBar> {
        let now_minute = now_us / MINUTE_US;
        let midnight = now_minute - now_minute % 1_440;
        self.bars
            .iter()
            .filter(move |bar| bar.minute >= midnight && bar.minute <= now_minute)
    }
}
