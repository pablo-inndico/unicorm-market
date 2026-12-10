//! Order-flow imbalance (OFI) at the best quotes.
//!
//! Definition: net signed change of the best bid and ask queues between two
//! consecutive published book states; demand added or supply removed is
//! positive.
//! Formula: `e_n = I{Pb_n >= Pb_n-1} qb_n - I{Pb_n <= Pb_n-1} qb_n-1
//!                 - I{Pa_n <= Pa_n-1} qa_n + I{Pa_n >= Pa_n-1} qa_n-1`,
//! `OFI_W = sum of e_n over the last W`, normalized by the mean best depth
//! `(qb + qa) / 2` of the same events; `z = OFI_5s / rms(OFI_5s)` over the
//! last ten minutes of one-second samples.
//! Source: Cont, Kukanov and Stoikov (2014), "The Price Impact of Order
//! Book Events", Journal of Financial Econometrics 12(1).
//! Hypothesis: an unusually large net flow (|z| >= 2.5), confirmed by the
//! one-second window, continues in the same direction. The published effect
//! is contemporaneous or seconds ahead, so persistence to the trade horizon
//! is NOT assumed: it is measured by first-passage frequencies.
//! Parameters: the windows, the scale and the threshold above are the
//! defaults of `OfiSettings`; the values in force come from the operation
//! settings snapshot.
//! Limitation: inputs are the 100 ms diff-depth states, not single order
//! events, so flow inside one frame is netted.
use crate::{BestQuote, Direction, RollingScale};
use std::collections::VecDeque;
use v2_operation_settings::OfiSettings;

/// One book-state increment `e_n`, in base units.
pub fn ofi_increment(previous: &BestQuote, current: &BestQuote) -> f64 {
    let side = |now_price: f64, now_q: f64, was_price: f64, was_q: f64, improves: bool| {
        if now_price == was_price {
            now_q - was_q
        } else if improves {
            now_q
        } else {
            -was_q
        }
    };
    let (p, c) = (previous, current);
    let bid = side(
        c.bid_price,
        c.bid_quantity,
        p.bid_price,
        p.bid_quantity,
        c.bid_price > p.bid_price,
    );
    let ask = side(
        c.ask_price,
        c.ask_quantity,
        p.ask_price,
        p.ask_quantity,
        c.ask_price < p.ask_price,
    );
    bid - ask
}

/// Increments of the last `window_us`.
#[derive(Clone, Debug)]
pub struct OfiWindow {
    window_us: u64,
    /// `(time, increment, mean best depth)` of each book state.
    events: VecDeque<(u64, f64, f64)>,
    previous: Option<BestQuote>,
    since_us: Option<u64>,
}

impl OfiWindow {
    pub fn new(window_us: u64) -> Self {
        Self {
            window_us,
            events: VecDeque::new(),
            previous: None,
            since_us: None,
        }
    }
    /// Offers the best quotes of a new book state.
    pub fn push(&mut self, now_us: u64, quote: BestQuote) {
        self.evict(now_us);
        if let Some(previous) = self.previous.replace(quote) {
            let depth = (quote.bid_quantity + quote.ask_quantity) / 2.0;
            let increment = ofi_increment(&previous, &quote);
            self.events.push_back((now_us, increment, depth));
        } else {
            self.since_us = Some(now_us);
        }
    }
    /// Forgets everything: the next quote is a reference, not a flow. Used
    /// when the book lost continuity.
    pub fn reset(&mut self) {
        self.events.clear();
        self.previous = None;
        self.since_us = None;
    }
    fn evict(&mut self, now_us: u64) {
        while self
            .events
            .front()
            .is_some_and(|(at, ..)| at.saturating_add(self.window_us) < now_us)
        {
            self.events.pop_front();
        }
    }
    /// Net flow in base units; `None` until one full window was observed.
    pub fn flow(&mut self, now_us: u64) -> Option<f64> {
        if now_us < self.since_us?.saturating_add(self.window_us) {
            return None;
        }
        self.evict(now_us);
        Some(self.events.iter().map(|(_, increment, _)| increment).sum())
    }
    /// Net flow divided by the mean best depth of the window's events.
    pub fn normalized(&mut self, now_us: u64) -> Option<f64> {
        let flow = self.flow(now_us)?;
        if self.events.is_empty() {
            return Some(0.0);
        }
        let depth: f64 = self.events.iter().map(|(.., depth)| depth).sum();
        let mean = depth / self.events.len() as f64;
        (mean.is_finite() && mean > 0.0).then(|| flow / mean)
    }
}

/// Normalized flows and their score against the recent scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OfiReading {
    pub fast: f64,
    pub slow: f64,
    /// `slow` divided by the rolling RMS of earlier `slow` samples.
    pub z: f64,
}

impl OfiReading {
    /// The proposed direction, if the flow is unusual and confirmed.
    pub fn direction(&self, settings: &OfiSettings) -> Option<Direction> {
        if self.z.abs() < settings.z_threshold || self.fast * self.z <= 0.0 {
            return None;
        }
        Some(if self.z > 0.0 {
            Direction::Up
        } else {
            Direction::Down
        })
    }
}

/// Fast and slow OFI windows with their rolling scale.
#[derive(Clone, Debug)]
pub struct OfiSignal {
    fast: OfiWindow,
    slow: OfiWindow,
    scale: RollingScale,
}

impl OfiSignal {
    pub fn new(settings: &OfiSettings) -> Self {
        let fast_us = settings.fast_window_ms * 1_000;
        Self {
            fast: OfiWindow::new(fast_us),
            slow: OfiWindow::new(settings.slow_window_ms * 1_000),
            scale: RollingScale::new(fast_us, settings.scale_samples, settings.scale_minimum),
        }
    }
    pub fn push(&mut self, now_us: u64, quote: BestQuote) {
        self.fast.push(now_us, quote);
        self.slow.push(now_us, quote);
    }
    /// Discards the flows after a loss of book continuity. The scale is
    /// kept: it describes the regime, not the lost interval.
    pub fn reset(&mut self) {
        self.fast.reset();
        self.slow.reset();
    }
    /// Scores the current flow against earlier samples, then adds it to the
    /// scale. `None` while a window or the scale is still filling.
    pub fn evaluate(&mut self, now_us: u64) -> Option<OfiReading> {
        let slow = self.slow.normalized(now_us)?;
        let fast = self.fast.normalized(now_us)?;
        let scale = self.scale.rms();
        self.scale.offer(now_us, slow);
        Some(OfiReading {
            fast,
            slow,
            z: slow / scale?,
        })
    }
}
