//! Hawkes-style intensity proxy, ported from V1.
//!
//! Definition: a running event intensity that jumps with each impulse and
//! decays back to a slow baseline.
//! Formula, as in V1: `decay = exp(-rate x dt)`, `base = retention x
//! base_before + (1 - retention) x impulse`, `intensity = clamp(base +
//! decay x (intensity_before - base_before) + jump x impulse, 0, cap)`,
//! `excitation = max(intensity - base, 0)`.
//! Units: elapsed time in microseconds, converted to seconds by the one
//! named conversion; the impulse and the intensity share the unit of the
//! impulse the host feeds (V1 fed a clamped activity score).
//! Source: Hawkes (1971), "Spectra of Some Self-Exciting and Mutually
//! Exciting Point Processes", Biometrika 58(1), for the shape only.
//! Honest status: this is NOT a fitted Hawkes process. The decay 1.35 per
//! second, the retention 0.97 and the jump 0.35 are V1 constants written
//! by hand, never estimated from event times, and there is no branching
//! ratio or likelihood behind them. They are keys of `gauge_hawkes_proxy`.
//! It has no side, so it is a gauge and not a piece. Nothing is validated.
use v2_operation_settings::HawkesProxyGaugeSettings;

use crate::pieces::seconds_from_micros;

/// Baseline and intensity after the newest event.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HawkesProxy {
    base: f64,
    intensity: f64,
}

impl HawkesProxy {
    /// The state after one more event `elapsed_us` after the earlier one;
    /// the earlier state is not changed. `None` on an impulse that is
    /// negative or not finite.
    #[must_use]
    pub fn observe(
        self,
        elapsed_us: u64,
        impulse: f64,
        keys: &HawkesProxyGaugeSettings,
    ) -> Option<Self> {
        if !(impulse.is_finite() && impulse >= 0.0) {
            return None;
        }
        let decay = (-keys.decay_per_second * seconds_from_micros(elapsed_us)).exp();
        let base = keys.base_retention * self.base + (1.0 - keys.base_retention) * impulse;
        let intensity = base + decay * (self.intensity - self.base) + keys.jump * impulse;
        Some(Self {
            base,
            intensity: intensity.clamp(0.0, keys.intensity_cap),
        })
    }

    #[must_use]
    pub const fn base(&self) -> f64 {
        self.base
    }
    #[must_use]
    pub const fn intensity(&self) -> f64 {
        self.intensity
    }
    /// Intensity above the baseline, never negative.
    #[must_use]
    pub fn excitation(&self) -> f64 {
        (self.intensity - self.base).max(0.0)
    }
}

#[cfg(test)]
mod spec {
    use super::*;

    fn keys() -> HawkesProxyGaugeSettings {
        HawkesProxyGaugeSettings::default()
    }

    #[test]
    fn one_impulse_follows_the_v1_recursion() {
        let state = HawkesProxy::default().observe(0, 1.0, &keys()).unwrap();
        assert!((state.base() - 0.03).abs() < 1e-12);
        assert!((state.intensity() - 0.38).abs() < 1e-12);
        assert!((state.excitation() - 0.35).abs() < 1e-12);
    }

    #[test]
    fn excitation_decays_with_the_elapsed_time() {
        let hit = HawkesProxy::default().observe(0, 1.0, &keys()).unwrap();
        let later = hit.observe(1_000_000, 0.0, &keys()).unwrap();
        // base 0.97 x 0.03; excitation 0.35 x exp(-1.35)
        assert!((later.base() - 0.0291).abs() < 1e-12);
        assert!((later.excitation() - 0.35 * (-1.35_f64).exp()).abs() < 1e-12);
        let much_later = hit.observe(60_000_000, 0.0, &keys()).unwrap();
        assert!(much_later.excitation() < 1e-12);
    }

    #[test]
    fn the_intensity_is_capped_and_never_negative() {
        let mut state = HawkesProxy::default();
        for _ in 0..200 {
            state = state.observe(1_000, 100.0, &keys()).unwrap();
        }
        assert_eq!(state.intensity(), 10.0);
        assert!(
            HawkesProxy::default()
                .observe(0, 0.0, &keys())
                .unwrap()
                .intensity()
                >= 0.0
        );
    }

    #[test]
    fn the_same_events_give_the_same_state_and_a_bad_impulse_is_refused() {
        let run = || {
            HawkesProxy::default()
                .observe(0, 0.5, &keys())
                .and_then(|state| state.observe(250_000, 0.8, &keys()))
        };
        assert_eq!(run(), run());
        assert_eq!(HawkesProxy::default().observe(0, -1.0, &keys()), None);
        assert_eq!(HawkesProxy::default().observe(0, f64::NAN, &keys()), None);
    }
}
