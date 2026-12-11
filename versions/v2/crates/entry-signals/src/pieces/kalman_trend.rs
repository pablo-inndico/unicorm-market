//! Kalman trend, ported from V1 (a "literature-inspired proxy" there).
//!
//! Definition: how far the newest price stands from a scalar Kalman estimate
//! of the price, in basis points of that estimate.
//! Formula, as in V1: `p = max(variance + q, q)`, `gain = p / (p + r)`,
//! `innovation = price - filtered`, `filtered += gain x innovation`,
//! `variance = clamp((1 - gain) x p, floor, ceiling)`, `pressure += alpha x
//! (observed_pressure - pressure)`, `innovation_bps = clamp(innovation /
//! filtered x 10^4, -cap, cap)`. The reading is `innovation_bps`; it warms up
//! until `min_observations`.
//! Units: prices in quote per base, basis points out.
//! Source: Kalman (1960), "A New Approach to Linear Filtering and Prediction
//! Problems", Journal of Basic Engineering 82(1), local-level model.
//! Honest status: `q = 0.25` and `r = 1` are in squared price units, so the
//! gain is the same constant (about 0.39 at steady state) on every symbol and
//! the filter is in practice a fixed exponential average, not a fitted
//! filter. The clamp of the variance to `[0.1, 10]` is also in price units.
//! One deviation from V1: the state starts at the first observed price
//! instead of at a price of zero, which only removes V1's start-up
//! transient. V1's confidence `1 - variance / 10` is not carried. The vote
//! threshold and saturation are this port's hypothesis parameters. Nothing
//! is validated.
use v2_operation_settings::{KalmanTrendPieceSettings, OperationSnapshot};

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use super::{measure, units};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "kalman_trend",
    family: EvidenceFamily::Structure,
    role: HorizonRole::Timing,
};

/// State of the scalar filter after its newest observation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KalmanTrend {
    filtered_price: f64,
    filtered_pressure: f64,
    price_variance: f64,
    innovation_bps: f64,
    observations: usize,
}

impl KalmanTrend {
    /// The state after a first observation; `None` unless the price is
    /// positive and both numbers are finite.
    #[must_use]
    pub fn start(price: f64, pressure: f64) -> Option<Self> {
        (price.is_finite() && price > 0.0 && pressure.is_finite()).then_some(Self {
            filtered_price: price,
            filtered_pressure: pressure,
            price_variance: 1.0,
            innovation_bps: 0.0,
            observations: 1,
        })
    }

    /// The state after one more observation; the earlier state is not
    /// changed. `None` on a price or pressure that is not usable.
    #[must_use]
    pub fn observe(
        self,
        price: f64,
        pressure: f64,
        keys: &KalmanTrendPieceSettings,
    ) -> Option<Self> {
        if !(price.is_finite() && price > 0.0 && pressure.is_finite()) {
            return None;
        }
        let predicted = (self.price_variance + keys.process_variance).max(keys.process_variance);
        let gain = predicted / (predicted + keys.measurement_variance);
        let innovation = price - self.filtered_price;
        let filtered_price = self.filtered_price + gain * innovation;
        let cap = keys.innovation_cap_bps;
        Some(Self {
            filtered_price,
            filtered_pressure: self.filtered_pressure
                + keys.pressure_alpha * (pressure - self.filtered_pressure),
            price_variance: ((1.0 - gain) * predicted)
                .clamp(keys.variance_floor, keys.variance_ceiling),
            innovation_bps: units::change_bps(filtered_price, filtered_price + innovation)?
                .clamp(-cap, cap),
            observations: self.observations.saturating_add(1),
        })
    }

    #[must_use]
    pub const fn filtered_price(&self) -> f64 {
        self.filtered_price
    }
    #[must_use]
    pub const fn filtered_pressure(&self) -> f64 {
        self.filtered_pressure
    }
    #[must_use]
    pub const fn observations(&self) -> usize {
        self.observations
    }
}

/// The signed measurement: positive votes up.
fn signed(state: KalmanTrend, keys: &KalmanTrendPieceSettings) -> Measured<f64> {
    if state.observations < keys.min_observations {
        return Measured::WarmingUp;
    }
    measure::finite(state.innovation_bps)
}

/// Freezes one reading as the `kalman_trend` piece.
pub fn kalman_trend_piece(
    reading: Frozen<KalmanTrend>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.kalman_trend.scale(),
        reading.then(|state| signed(state, &settings.pieces.kalman_trend)),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::pieces::invariants::near;

    fn keys() -> KalmanTrendPieceSettings {
        KalmanTrendPieceSettings::default()
    }

    fn settled(innovation_bps: f64) -> KalmanTrend {
        let start = KalmanTrend::start(100.0, 0.0).unwrap();
        KalmanTrend {
            innovation_bps,
            observations: 30,
            ..start
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(kalman_trend_piece, settled(5.0), settled(-5.0));
    }

    #[test]
    fn one_update_follows_the_v1_recursion() {
        let state = KalmanTrend::start(100.0, 0.0).unwrap();
        let next = state.observe(100.09, 1.0, &keys()).unwrap();
        // p = 1 + 0.25, gain = 1.25 / 2.25, filtered = 100 + gain x 0.09
        let gain = 1.25 / 2.25;
        near(next.filtered_price(), 100.0 + gain * 0.09);
        near(next.filtered_pressure(), 0.3);
        near(next.innovation_bps, 0.09 / (100.0 + gain * 0.09) * 10_000.0);
        near(next.price_variance, (1.0 - gain) * 1.25);
        assert_eq!(next.observations(), 2);
    }

    #[test]
    fn the_innovation_is_capped_and_the_variance_stays_within_its_bounds() {
        let mut state = KalmanTrend::start(100.0, 0.0).unwrap();
        state = state.observe(120.0, 0.0, &keys()).unwrap();
        assert_eq!(state.innovation_bps, 50.0);
        for _ in 0..50 {
            state = state.observe(120.0, 0.0, &keys()).unwrap();
        }
        assert!(state.price_variance >= 0.1 && state.price_variance <= 10.0);
        assert!(state.innovation_bps.abs() < 1e-6);
    }

    #[test]
    fn the_filter_warms_up_and_refuses_a_price_that_is_not_one() {
        let young = KalmanTrend {
            observations: 29,
            ..settled(5.0)
        };
        assert_eq!(
            reason(kalman_trend_piece, young),
            Some(Abstention::WarmingUp)
        );
        assert_eq!(
            reason(kalman_trend_piece, settled(0.9)),
            Some(Abstention::NoSignal)
        );
        assert_eq!(KalmanTrend::start(0.0, 0.0), None);
        assert_eq!(settled(5.0).observe(f64::NAN, 0.0, &keys()), None);
        near(strength(kalman_trend_piece, settled(-5.0)), -0.5);
    }
}
