//! Settings of the V1 state measures. Every constant is the V1 value and
//! none is validated.

bounded_section! {
    /// Transition pressure (`gauges::transition_pressure`).
    TransitionPressureGaugeSettings, "gauge_transition_pressure", {
        /// Trade response that counts as fully aligned.
        response_scale_bps: f64 = 2.0 => 0.01..=1_000.0,
        continuation_persistence: f64 = 0.50 => 0.0..=1.0,
        continuation_firmness: f64 = 0.25 => 0.0..=1.0,
        continuation_response: f64 = 0.25 => 0.0..=1.0,
        exhaustion_fragility: f64 = 0.45 => 0.0..=1.0,
        exhaustion_fading: f64 = 0.35 => 0.0..=1.0,
        exhaustion_no_response: f64 = 0.20 => 0.0..=1.0,
        failed_fragility: f64 = 0.40 => 0.0..=1.0,
        failed_fading: f64 = 0.20 => 0.0..=1.0,
        failed_adverse: f64 = 0.40 => 0.0..=1.0
    }
}
