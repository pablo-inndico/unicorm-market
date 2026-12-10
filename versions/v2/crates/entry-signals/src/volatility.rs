//! Volatility forecast for the trade horizon from one-minute ranges.
//!
//! Definition: the expected standard deviation of the midpoint return over
//! the next `horizon`, in basis points.
//! Formula: per-minute Parkinson variance `v_i = ln(high_i / low_i)^2 /
//! (4 ln 2)`; `V_w` is its mean over the last `w` minutes for the short,
//! medium and long windows; the forecast is the equal-weight mean of the
//! windows that are at least 90 % observed and
//! `sigma = sqrt(V x horizon_minutes) x 10^4`.
//! Sources: Parkinson (1980), "The Extreme Value Method for Estimating the
//! Variance of the Rate of Return", Journal of Business 53(1) (the range is
//! about five times as efficient as squared returns); Corsi (2009), "A
//! Simple Approximate Long-Memory Model of Realized Volatility", Journal of
//! Financial Econometrics 7(2) (volatility is forecast by a cascade of
//! horizons; equal weights are the unfitted form of that cascade).
//! Hypothesis: the next ten minutes resemble a blend of the last ten
//! minutes, the last hour and the last day better than the last ten
//! minutes alone. Validation: the forecast is recorded with every
//! candidate next to the realized volatility the barriers use, and
//! compared with the realized range afterwards, before it replaces it.
//! Limitations: the range of a discretely sampled midpoint is biased
//! slightly down; hour-of-day seasonality is not modelled.
use crate::{MinuteBar, MinuteBars};
use v2_operation_settings::VolatilitySettings;

/// Mean Parkinson variance per minute over the last `minutes`; `None`
/// unless at least 90 % of those minutes were observed.
fn window_variance(bars: &MinuteBars, now_us: u64, minutes: u64) -> Option<f64> {
    let four_ln_two = 4.0 * std::f64::consts::LN_2;
    let (mut sum, mut count) = (0.0, 0u64);
    for bar in bars.recent(now_us, minutes) {
        let MinuteBar { high, low, .. } = *bar;
        if high >= low && low > 0.0 {
            sum += (high / low).ln().powi(2) / four_ln_two;
            count += 1;
        }
    }
    (count > 0 && count * 10 >= minutes * 9).then(|| sum / count as f64)
}

/// Forecast volatility of the next `horizon_secs`, in basis points. The
/// short window is required; longer windows join when they are covered.
pub fn forecast_sigma_bps(
    bars: &MinuteBars,
    now_us: u64,
    horizon_secs: u64,
    settings: &VolatilitySettings,
) -> Option<f64> {
    let short = window_variance(bars, now_us, settings.short_minutes)?;
    let (mut sum, mut windows) = (short, 1.0);
    for minutes in [settings.medium_minutes, settings.long_minutes] {
        if let Some(variance) = window_variance(bars, now_us, minutes) {
            sum += variance;
            windows += 1.0;
        }
    }
    let sigma = (sum / windows * horizon_secs as f64 / 60.0).sqrt() * 10_000.0;
    sigma.is_finite().then_some(sigma)
}
