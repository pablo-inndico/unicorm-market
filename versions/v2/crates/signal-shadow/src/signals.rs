//! The signals of one instrument and the candidates they propose.
use std::collections::HashMap;
use v2_entry_signals::{BestQuote, Direction, OfiSignal, QueueDepletion, SweepDetector};
use v2_operation_settings::SharedOperationSnapshot;
use v2_risk_contracts::TradeSide;
use v2_runtime_core::UnixMicros;

/// Source of an entry candidate.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Algorithm {
    Ofi,
    QueueDepletion,
    Sweep,
    /// Control group: alternating sides on a clock, never traded. Its
    /// first-passage frequencies are what "no signal" looks like.
    Baseline,
}

impl Algorithm {
    pub const ALL: [Self; 4] = [Self::Ofi, Self::QueueDepletion, Self::Sweep, Self::Baseline];
    pub fn name(self) -> &'static str {
        match self {
            Self::Ofi => "ofi",
            Self::QueueDepletion => "queue-depletion",
            Self::Sweep => "sweep",
            Self::Baseline => "baseline",
        }
    }
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|algorithm| algorithm.name() == text)
    }
    /// Whether candidates of this algorithm may be offered to Risk.
    pub fn tradable(self) -> bool {
        self != Self::Baseline
    }
}

/// One entry candidate proposed by a signal.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub algorithm: Algorithm,
    pub side: TradeSide,
    /// The signal's main reading (z-score, depletion or range in bps).
    pub value: f64,
    pub detail: String,
}

fn side_of(direction: Direction) -> TradeSide {
    match direction {
        Direction::Up => TradeSide::Long,
        Direction::Down => TradeSide::Short,
    }
}

/// All signals of the instrument with their candidate spacing. The
/// spacing bounds the overlap of the virtual paths of one algorithm and
/// side; it and the control period are `CadenceSettings`.
pub struct SignalBoard {
    settings: SharedOperationSnapshot,
    ofi: OfiSignal,
    depletion: QueueDepletion,
    sweeps: SweepDetector,
    last: HashMap<(Algorithm, bool), UnixMicros>,
    baseline_due_us: UnixMicros,
    baseline_side: TradeSide,
}

impl SignalBoard {
    pub fn new(started_us: UnixMicros, settings: SharedOperationSnapshot) -> Self {
        Self {
            ofi: OfiSignal::new(&settings.ofi),
            depletion: QueueDepletion::default(),
            sweeps: SweepDetector::new(&settings.sweep),
            last: HashMap::new(),
            baseline_due_us: started_us + settings.cadence.baseline_period_secs * 1_000_000,
            settings,
            baseline_side: TradeSide::Long,
        }
    }
    /// Best quotes of a new, continuous book state.
    pub fn on_quote(&mut self, now_us: UnixMicros, quote: BestQuote) {
        self.ofi.push(now_us, quote);
        self.depletion.push(quote);
    }
    /// One public aggressor trade; `Up` is an aggressive buy.
    pub fn on_trade(
        &mut self,
        now_us: UnixMicros,
        aggressor: Direction,
        price: f64,
        quantity: f64,
    ) {
        self.sweeps.push(now_us, aggressor, price, quantity);
    }
    /// The book lost continuity: book-derived state restarts.
    pub fn reset(&mut self) {
        self.ofi.reset();
        self.depletion.reset();
    }
    fn spaced(&mut self, now_us: UnixMicros, algorithm: Algorithm, side: TradeSide) -> bool {
        let key = (algorithm, side == TradeSide::Long);
        let spacing_us = self.settings.cadence.spacing_secs * 1_000_000;
        let due = self
            .last
            .get(&key)
            .is_none_or(|last| now_us >= last + spacing_us);
        if due {
            self.last.insert(key, now_us);
        }
        due
    }
    /// Candidates due now. Call on every tick: it also feeds the OFI scale.
    pub fn poll(&mut self, now_us: UnixMicros) -> Vec<Proposal> {
        let mut found = Vec::new();
        if let Some(reading) = self.ofi.evaluate(now_us) {
            if let Some(direction) = reading.direction(&self.settings.ofi) {
                let detail = format!(
                    "z {:.2} ofi5s {:.3} ofi1s {:.3}",
                    reading.z, reading.slow, reading.fast
                );
                found.push((Algorithm::Ofi, direction, reading.z, detail));
            }
        }
        if let Some(reading) = self.depletion.reading() {
            if let Some(direction) = reading.direction(&self.settings.depletion) {
                let value = reading.ask_depletion.max(reading.bid_depletion);
                let detail = format!(
                    "ask {:.2} bid {:.2} imbalance {:.2}",
                    reading.ask_depletion, reading.bid_depletion, reading.imbalance
                );
                found.push((Algorithm::QueueDepletion, direction, value, detail));
            }
        }
        if let Some(reading) = self.sweeps.reading(now_us) {
            let detail = format!(
                "range {:.2} bps qty {:.3} share {:.2} prices {}",
                reading.range_bps, reading.quantity, reading.share, reading.prices
            );
            found.push((
                Algorithm::Sweep,
                reading.direction,
                reading.range_bps,
                detail,
            ));
        }
        let mut proposals = Vec::new();
        for (algorithm, direction, value, detail) in found {
            let side = side_of(direction);
            if self.spaced(now_us, algorithm, side) {
                proposals.push(Proposal {
                    algorithm,
                    side,
                    value,
                    detail,
                });
            }
        }
        if now_us >= self.baseline_due_us {
            self.baseline_due_us = now_us + self.settings.cadence.baseline_period_secs * 1_000_000;
            let side = self.baseline_side;
            self.baseline_side = match side {
                TradeSide::Long => TradeSide::Short,
                TradeSide::Short => TradeSide::Long,
            };
            proposals.push(Proposal {
                algorithm: Algorithm::Baseline,
                side,
                value: 0.0,
                detail: "clock".to_owned(),
            });
        }
        proposals
    }
}
