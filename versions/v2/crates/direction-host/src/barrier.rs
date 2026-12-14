//! Producer of the existing `BarrierRequest` from a measurement and its
//! zone map. MEASUREMENT ONLY: the request is wrapped in
//! `MeasurementBarrier` and is meant for the shadow execution port alone.
//! It is not a prediction, grants no entry authority and reaches no order
//! path; the `BarrierRequest` type itself is unchanged.
//!
//! Rule: a measurement that names a side, with a zone on both sides of the
//! price, proposes the zone ahead as the target and the zone behind as the
//! stop, both as distances in basis points from the midpoint. The horizon
//! is the operation horizon of the general settings carried by the input
//! view, as the barrier contract requires, and the request expires with
//! the zone map or at that horizon, whichever comes first.
use std::sync::Arc;

use v2_analysis_contracts::{
    AnalysisInputView, BarrierReference, BarrierRequest, BarrierSide, ForecastHorizon,
    PAYOFF_POLICY_VERSION,
};
use v2_entry_signals::Direction;

use crate::{Call, Measurement};

/// A `BarrierRequest` produced by measurement, for the shadow port only.
#[derive(Clone, Debug)]
pub struct MeasurementBarrier(BarrierRequest);

impl MeasurementBarrier {
    /// The request, for the shadow execution port.
    #[must_use]
    pub const fn for_shadow(&self) -> &BarrierRequest {
        &self.0
    }
}

/// The barrier request `measurement` proposes over `view`; `None` without
/// a side or without a zone on each side of the price.
#[must_use]
pub fn measurement_barrier(
    measurement: &Measurement,
    view: Arc<AnalysisInputView>,
) -> Option<MeasurementBarrier> {
    let Call::Side { direction, .. } = measurement.call() else {
        return None;
    };
    let zones = measurement.zones()?;
    let (above, below) = (
        zones.ceiling()?.distance_bps(),
        zones.floor()?.distance_bps(),
    );
    let (side, target_distance_bps, stop_distance_bps) = match direction {
        Direction::Up => (BarrierSide::Long, above, below),
        Direction::Down => (BarrierSide::Short, below, above),
    };
    let horizon_us = view.settings.candidate().operation_horizon_us;
    let deadline_us = view.assessed_at_us.checked_add(horizon_us)?;
    Some(MeasurementBarrier(BarrierRequest {
        schema_version: 1,
        policy_version: PAYOFF_POLICY_VERSION.to_owned(),
        side,
        reference: BarrierReference::Midpoint,
        target_distance_bps,
        stop_distance_bps,
        horizon: ForecastHorizon::ElapsedTime {
            duration_us: horizon_us,
        },
        expires_at_us: zones.expires_at_us().min(deadline_us),
        input: view,
    }))
}
