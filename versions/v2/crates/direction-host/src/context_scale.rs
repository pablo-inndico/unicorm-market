//! Context windows that follow the volatility.
//!
//! Definition: with `s(w)` the standard deviation of the one-minute log
//! returns of the closes of the last `w` (`location::usual_move` over one
//! minute), the scale of an instant is
//! `k = clamp(s(recent_us) / s(reference_us), min_scale, max_scale)`, and
//! the decision reads its three context rungs over `k` times their
//! windows (`OperationSnapshot::with_context_scale`), and its thesis
//! over `k` times its window when `context_scale.thesis` is on. It is `1`
//! while the key is off or either deviation is unknown.
//! Rationale: a quiet market moves little in a long window, so a long
//! context mostly repeats an old trend and blocks the fast thesis; a
//! wild one moves a lot in a short window, so a short context reads
//! noise. The windows are measured in time; scaling them by relative
//! volatility measures them in comparable amounts of movement, the way
//! volatility-scaled time ("business time") is used for intraday returns
//! (Andersen and Bollerslev, 1997, "Intraday periodicity and volatility
//! persistence in financial markets").
//! Hypothesis: on 2026-12-14 18:45-18:53 Madrid, after a rebound, the
//! fixed 20/40/80-minute context read nothing while the 5-minute thesis
//! already read the fall that followed.
//! Validation: unit tests; the shadow run with the key on against the
//! same market with it off. The bounds are a proposal, not fitted.
use v2_operation_settings::OperationSnapshot;

use crate::location::usual_move;
use crate::state::RollingState;

const MINUTE_US: u64 = 60_000_000;

/// The scale of the context windows at `now_us`.
#[must_use]
pub fn context_scale(state: &RollingState, now_us: u64, settings: &OperationSnapshot) -> f64 {
    let keys = &settings.direction.context_scale;
    if !keys.enabled {
        return 1.0;
    }
    let deviation = |window_us: u64| {
        let closes: Vec<f64> = state
            .bars
            .recent(now_us, window_us / MINUTE_US)
            .map(|bar| bar.close)
            .collect();
        usual_move(&closes, 1.0)
    };
    match (deviation(keys.recent_us), deviation(keys.reference_us)) {
        (Some(recent), Some(reference)) => scale(recent, reference, keys.min_scale, keys.max_scale),
        _ => 1.0,
    }
}

/// `recent / reference` inside `[min, max]`; `1` when not finite.
#[must_use]
pub fn scale(recent: f64, reference: f64, min: f64, max: f64) -> f64 {
    let ratio = recent / reference;
    if ratio.is_finite() {
        ratio.clamp(min, max)
    } else {
        1.0
    }
}

#[cfg(test)]
#[path = "context_scale_spec.rs"]
mod spec;
