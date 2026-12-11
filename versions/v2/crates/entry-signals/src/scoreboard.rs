//! The direction scoreboard: side-hit and signed return of recorded
//! decisions against a clock control.
use crate::units::PriceQuotePerBase;
use v2_operation_settings::OperationSnapshot;

use crate::Direction;
use crate::pieces::change_bps;

/// One recorded decision of a piece or of the fusion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordedDecision {
    pub at_us: u64,
    pub reference_price: PriceQuotePerBase,
    /// `None` is NO_TRADE.
    pub side: Option<Direction>,
}

/// One point of the later price path, by exchange time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PricePoint {
    pub at_us: u64,
    pub price: PriceQuotePerBase,
}

/// The score of one stream at one horizon.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HorizonScore {
    samples: usize,
    hit_rate: Option<f64>,
    mean_signed_bps: Option<f64>,
    standard_error_bps: Option<f64>,
}

impl HorizonScore {
    #[must_use]
    pub const fn samples(&self) -> usize {
        self.samples
    }
    /// Share of decisions whose side the price followed.
    #[must_use]
    pub const fn hit_rate(&self) -> Option<f64> {
        self.hit_rate
    }
    /// Mean return in the direction of the decision, in basis points.
    #[must_use]
    pub const fn mean_signed_bps(&self) -> Option<f64> {
        self.mean_signed_bps
    }
    /// Standard error of that mean; needs two samples.
    #[must_use]
    pub const fn standard_error_bps(&self) -> Option<f64> {
        self.standard_error_bps
    }
}

/// Scores of one stream and of the control at the three horizons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scorecard {
    horizons_us: [u64; 3],
    piece: [HorizonScore; 3],
    control: [HorizonScore; 3],
    settings_fingerprint: u64,
}

impl Scorecard {
    #[must_use]
    pub const fn horizons_us(&self) -> [u64; 3] {
        self.horizons_us
    }
    #[must_use]
    pub const fn piece(&self) -> &[HorizonScore; 3] {
        &self.piece
    }
    #[must_use]
    pub const fn control(&self) -> &[HorizonScore; 3] {
        &self.control
    }
    #[must_use]
    pub const fn settings_fingerprint(&self) -> u64 {
        self.settings_fingerprint
    }
    /// Mean signed return of the stream minus that of the control.
    #[must_use]
    pub fn advantage_bps(&self) -> [Option<f64>; 3] {
        let gap =
            |i: usize| Some(self.piece[i].mean_signed_bps? - self.control[i].mean_signed_bps?);
        [gap(0), gap(1), gap(2)]
    }
}

/// The side of the clock control at `at_us`: up in even periods, down in
/// odd ones. It knows nothing about the market.
#[must_use]
pub fn control_side(at_us: u64, period_us: u64) -> Direction {
    if (at_us / period_us.max(1)) % 2 == 0 {
        Direction::Up
    } else {
        Direction::Down
    }
}

/// The score of signed returns that span `span_us` at `horizon_us`.
fn summarize(returns_bps: &[f64], span_us: u64, horizon_us: u64) -> HorizonScore {
    let samples = returns_bps.len();
    if samples == 0 {
        return HorizonScore::default();
    }
    let count = samples as f64;
    let mean = returns_bps.iter().sum::<f64>() / count;
    let hits = returns_bps.iter().filter(|r| **r > 0.0).count() as f64;
    // Returns over a horizon longer than the spacing of the decisions
    // overlap and are not independent: only the horizons that fit in the
    // span count as independent samples.
    let independent = (span_us / horizon_us.max(1) + 1).min(samples as u64) as f64;
    let error = (samples > 1 && independent > 1.0).then(|| {
        let squares: f64 = returns_bps.iter().map(|r| (r - mean).powi(2)).sum();
        (squares / (count - 1.0) / independent).sqrt()
    });
    HorizonScore {
        samples,
        hit_rate: Some(hits / count),
        mean_signed_bps: Some(mean),
        standard_error_bps: error,
    }
}

/// Scores `decisions` against `path`, which is ordered by time.
///
/// Definition: for each decision with a side and each horizon, the return
/// from the reference price to the first price at or after the horizon,
/// signed by the side, in basis points. A decision without a side or
/// without a later price is not scored. The control takes, at the same
/// instants, the side the clock gives it.
/// Formula: `hit_rate = share of positive signed returns`; `mean =
/// sum(r) / n`; `standard error = s / sqrt(n_ind)` with `s` the sample
/// standard deviation and `n_ind = min(n, span / horizon + 1)` the
/// horizons that fit between the first and the last scored decision.
/// Rationale: overlapping returns are autocorrelated, Hansen and Hodrick
/// (1980), Journal of Political Economy 88(5); counting only the
/// independent horizons is a conservative approximation, not their
/// estimator.
#[must_use]
pub fn score(
    decisions: &[RecordedDecision],
    path: &[PricePoint],
    settings: &OperationSnapshot,
) -> Scorecard {
    let keys = &settings.direction.scoreboard;
    let horizons_us = keys.horizons_us();
    let score_at = |horizon_us: u64| {
        let (mut piece, mut control) = (Vec::new(), Vec::new());
        let (mut first_us, mut last_us) = (u64::MAX, 0);
        for decision in decisions {
            let Some(side) = decision.side else { continue };
            let Some(target_us) = decision.at_us.checked_add(horizon_us) else {
                continue;
            };
            let later = path.partition_point(|point| point.at_us < target_us);
            let Some(point) = path.get(later) else {
                continue;
            };
            let Some(move_bps) = change_bps(decision.reference_price, point.price) else {
                continue;
            };
            piece.push(side.sign() * move_bps);
            control.push(control_side(decision.at_us, keys.control_period_us).sign() * move_bps);
            first_us = first_us.min(decision.at_us);
            last_us = last_us.max(decision.at_us);
        }
        let span_us = last_us.saturating_sub(first_us);
        (
            summarize(&piece, span_us, horizon_us),
            summarize(&control, span_us, horizon_us),
        )
    };
    let scores = horizons_us.map(score_at);
    Scorecard {
        horizons_us,
        piece: scores.map(|(piece, _)| piece),
        control: scores.map(|(_, control)| control),
        settings_fingerprint: settings.fingerprint(),
    }
}

#[cfg(test)]
#[path = "scoreboard_spec.rs"]
mod spec;
