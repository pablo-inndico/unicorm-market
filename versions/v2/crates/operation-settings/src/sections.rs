//! The sections of the operation settings: one plain value type per concern.
//! Defaults are the documented hypothesis parameters of each formula; the
//! formula, source and hypothesis live with the code that applies them.

/// Declares a section: its fields, defaults and `prefix.field` text keys.
macro_rules! section {
    ($(#[$meta:meta])* $name:ident, $prefix:literal {
        $($(#[$field_meta:meta])* $field:ident: $kind:ty = $default:expr,)*
    }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name {
            $($(#[$field_meta])* pub $field: $kind,)*
        }
        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }
        impl $name {
            pub(crate) fn prefix(&self) -> &'static str {
                $prefix
            }
            /// `Some(parsed)` when `field` belongs to this section.
            pub(crate) fn set(&mut self, field: &str, value: &str) -> Option<bool> {
                match field {
                    $(stringify!($field) => Some(match value.parse() {
                        Ok(parsed) => {
                            self.$field = parsed;
                            true
                        }
                        Err(_) => false,
                    }),)*
                    _ => None,
                }
            }
            pub(crate) fn render(&self, lines: &mut Vec<String>) {
                $(lines.push(format!("{}.{} = {:?}", $prefix, stringify!($field), self.$field));)*
            }
        }
    };
}

section! {
    /// Order-flow imbalance signal (`entry-signals::ofi`).
    OfiSettings, "ofi" {
        /// Confirmation window.
        fast_window_ms: u64 = 1_000,
        /// Scored window.
        slow_window_ms: u64 = 5_000,
        /// One-per-fast-window samples of the RMS scale.
        scale_samples: usize = 600,
        /// Samples required before a score is stated.
        scale_minimum: usize = 120,
        /// Multiple of the usual flow that proposes a direction.
        z_threshold: f64 = 2.5,
    }
}

section! {
    /// Sweep detector (`entry-signals::sweep`).
    SweepSettings, "sweep" {
        window_ms: u64 = 500,
        min_range_bps: f64 = 1.0,
        min_prices: usize = 3,
        /// Share of the window's aggressor quantity on the sweeping side.
        min_share: f64 = 0.8,
    }
}

section! {
    /// Best-queue exhaustion signal (`entry-signals::depletion`).
    DepletionSettings, "depletion" {
        /// Fraction of its peak the exhausted queue must have lost.
        exhausted: f64 = 0.85,
        /// Largest fraction the other queue may have lost.
        intact: f64 = 0.30,
        min_imbalance: f64 = 0.6,
    }
}

section! {
    /// Market-context bucket (`entry-signals::context`).
    ContextSettings, "context" {
        /// One-minute returns of the trend.
        trend_minutes: u64 = 60,
        /// Share of the hourly range next to its extreme.
        extreme_fraction: f64 = 0.2,
        /// Trend score that counts as opposing the trade.
        opposing_z: f64 = 1.0,
        /// Share of a window's minutes that must have been observed.
        min_coverage: f64 = 0.9,
    }
}

section! {
    /// Volatility-scaled target and stop (`risk-shadow::barriers`).
    BarrierSettings, "barriers" {
        /// Volatility horizon; equals the trade deadline.
        horizon_secs: u64 = 600,
        /// Observed span required before barriers are stated.
        min_span_secs: u64 = 540,
        min_samples: usize = 480,
        stop_multiple: f64 = 1.0,
        target_multiple: f64 = 1.5,
        /// Floor of the target as a multiple of the round-trip cost.
        target_cost_multiple: f64 = 3.0,
        stop_min_bps: f64 = 8.0,
        stop_max_bps: f64 = 80.0,
        target_max_bps: f64 = 200.0,
    }
}

section! {
    /// Candidate cadence and virtual paths (`signal-shadow`).
    CadenceSettings, "cadence" {
        /// Minimum time between candidates of one algorithm and side.
        spacing_secs: u64 = 30,
        /// Period of the control-group candidates.
        baseline_period_secs: u64 = 60,
        /// Longest unobserved time before a virtual path is censored.
        path_max_gap_secs: u64 = 30,
        /// Silence of the depth feed after which it is restarted.
        feed_stall_secs: u64 = 20,
    }
}

section! {
    /// Walk-forward first-passage samples (`signal-shadow::calibration`).
    CalibrationSettings, "calibration" {
        /// Resolved candidates required before a probability is stated.
        min_samples: usize = 50,
        /// Most recent outcomes kept per sample.
        capacity: usize = 400,
    }
}

section! {
    /// History required before any entry is offered to Risk.
    WarmupSettings, "warmup" {
        /// Continuous live observation by this process, restarts included.
        live_secs: u64 = 600,
        /// The hourly range position must be known.
        require_range: bool = true,
        /// The hourly trend must be known.
        require_trend: bool = true,
    }
}

section! {
    /// Advantage a signal must show over the control group.
    ControlSettings, "control" {
        /// Whether the rule is enforced. Without it only Risk decides.
        required: bool = true,
        /// Expected net utility above the control's, in basis points.
        min_advantage_bps: f64 = 0.0,
        /// Standard errors of the difference subtracted from the advantage.
        uncertainty_multiple: f64 = 1.0,
    }
}
