//! A warm start: the history a restart would otherwise wait for.
//!
//! Every windowed reading is a difference of two grid samples, the usual
//! move reads the minute bars and the volume ratio reads its marks of
//! the day. Those three are the slow memory of the state: the context
//! rungs need the grid to reach 80 minutes back, the usual move four
//! hours of bars. `Warmth` is that memory, as plain values and as a
//! compact little-endian encoding (one fixed-size record per sample, bar
//! and mark). Fast memory (book flow scales, bands, rejections, held
//! votes) is not kept: it refills in minutes.
//! A warm start is refused when the grid step differs or the newest
//! sample is older than the gap allowed: the history would not be the
//! history of this market as it stands. Within the gap the running
//! totals go on from the newest sample, so a window across the gap
//! misses only the flow of the gap itself.
use v2_entry_signals::MinuteBar;

use crate::grid::{Beside, BookLevels, FlowTotals, Sample};

const MAGIC: &[u8; 8] = b"V2WARM01";

/// The slow memory of a rolling state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Warmth {
    pub step_us: u64,
    pub first_event_us: Option<u64>,
    pub samples: Vec<Sample>,
    pub bars: Vec<MinuteBar>,
    pub volume_marks: Vec<(u64, f64)>,
}

/// Why a warm start was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cold {
    /// The state already took events.
    NotEmpty,
    /// The grid step of the warmth is not the one of the settings.
    OtherStep,
    /// Nothing to resume from.
    Empty,
    /// The newest sample is older than the gap allowed.
    Stale,
}

struct Writer(Vec<u8>);

impl Writer {
    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn f64(&mut self, value: f64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn some(&mut self, value: Option<f64>) {
        self.f64(value.unwrap_or(f64::NAN));
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn u64(&mut self) -> Option<u64> {
        let (head, rest) = self.0.split_first_chunk::<8>()?;
        self.0 = rest;
        Some(u64::from_le_bytes(*head))
    }
    fn f64(&mut self) -> Option<f64> {
        self.u64().map(f64::from_bits)
    }
    fn some(&mut self) -> Option<Option<f64>> {
        self.f64().map(|value| (!value.is_nan()).then_some(value))
    }
    fn count(&mut self, record: usize) -> Option<usize> {
        let count = usize::try_from(self.u64()?).ok()?;
        (count.checked_mul(record)? <= self.0.len()).then_some(count)
    }
}

impl Warmth {
    /// The compact encoding.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer(Vec::with_capacity(32 + self.samples.len() * 120));
        out.0.extend_from_slice(MAGIC);
        out.u64(self.step_us);
        out.u64(self.first_event_us.unwrap_or(u64::MAX));
        out.u64(self.samples.len() as u64);
        for sample in &self.samples {
            out.u64(sample.at_us);
            out.some(sample.book.map(|book| book.mid));
            let book = sample.book.unwrap_or(BookLevels {
                mid: f64::NAN,
                spread_bps: 0.0,
                bid_depth_base: 0.0,
                ask_depth_base: 0.0,
            });
            for value in [book.spread_bps, book.bid_depth_base, book.ask_depth_base] {
                out.f64(value);
            }
            let flow = sample.flow;
            for value in [
                flow.buy_base,
                flow.sell_base,
                flow.buy_quote,
                flow.sell_quote,
            ] {
                out.f64(value);
            }
            out.some(sample.open_interest_base);
            out.f64(sample.beside.forced_buy_quote);
            out.f64(sample.beside.forced_sell_quote);
            out.some(sample.beside.spot_mid);
        }
        out.u64(self.bars.len() as u64);
        for bar in &self.bars {
            out.u64(bar.minute);
            for value in [
                bar.high,
                bar.low,
                bar.close,
                bar.traded_quote,
                bar.traded_base,
            ] {
                out.f64(value);
            }
        }
        out.u64(self.volume_marks.len() as u64);
        for (at_us, cumulative) in &self.volume_marks {
            out.u64(*at_us);
            out.f64(*cumulative);
        }
        out.0
    }

    /// Reads an encoding back; `None` for anything else, truncated or
    /// with bytes to spare.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut read = Reader(bytes.strip_prefix(MAGIC.as_slice())?);
        let step_us = read.u64()?;
        let first_event_us = Some(read.u64()?).filter(|first| *first != u64::MAX);
        let mut samples = Vec::with_capacity(read.count(13 * 8)?);
        for _ in 0..samples.capacity() {
            let at_us = read.u64()?;
            let mid = read.some()?;
            let (spread_bps, bid_depth_base, ask_depth_base) =
                (read.f64()?, read.f64()?, read.f64()?);
            let flow = FlowTotals {
                buy_base: read.f64()?,
                sell_base: read.f64()?,
                buy_quote: read.f64()?,
                sell_quote: read.f64()?,
            };
            samples.push(Sample {
                at_us,
                book: mid.map(|mid| BookLevels {
                    mid,
                    spread_bps,
                    bid_depth_base,
                    ask_depth_base,
                }),
                flow,
                open_interest_base: read.some()?,
                beside: Beside {
                    forced_buy_quote: read.f64()?,
                    forced_sell_quote: read.f64()?,
                    spot_mid: read.some()?,
                },
            });
        }
        let mut bars = Vec::with_capacity(read.count(6 * 8)?);
        for _ in 0..bars.capacity() {
            bars.push(MinuteBar {
                minute: read.u64()?,
                high: read.f64()?,
                low: read.f64()?,
                close: read.f64()?,
                traded_quote: read.f64()?,
                traded_base: read.f64()?,
            });
        }
        let mut volume_marks = Vec::with_capacity(read.count(2 * 8)?);
        for _ in 0..volume_marks.capacity() {
            volume_marks.push((read.u64()?, read.f64()?));
        }
        read.0.is_empty().then_some(Self {
            step_us,
            first_event_us,
            samples,
            bars,
            volume_marks,
        })
    }
}

impl crate::RollingState {
    /// The slow memory of this state.
    #[must_use]
    pub fn warmth(&self) -> Warmth {
        let mut bars: Vec<MinuteBar> = self.bars.recent(u64::MAX, u64::MAX).copied().collect();
        bars.reverse();
        Warmth {
            step_us: self.grid.step_us(),
            first_event_us: self.first_event_us(),
            samples: self.grid.samples().copied().collect(),
            bars,
            volume_marks: self.volume.all_marks().copied().collect(),
        }
    }

    /// Resumes an empty state from `warmth` at `now_us`, when its newest
    /// sample is at most `max_gap_us` old.
    pub fn resume(&mut self, warmth: Warmth, now_us: u64, max_gap_us: u64) -> Result<(), Cold> {
        if self.first_event_us().is_some() || !self.grid.is_empty() {
            return Err(Cold::NotEmpty);
        }
        if warmth.step_us != self.grid.step_us() {
            return Err(Cold::OtherStep);
        }
        let newest = warmth.samples.last().ok_or(Cold::Empty)?.at_us;
        if now_us.saturating_sub(newest) > max_gap_us {
            return Err(Cold::Stale);
        }
        self.grid.resume(warmth.samples);
        for bar in warmth.bars {
            self.bars.restore(bar);
        }
        for (at_us, cumulative) in warmth.volume_marks {
            self.volume.mark(at_us, cumulative);
        }
        self.resume_first_event(warmth.first_event_us);
        Ok(())
    }
}
