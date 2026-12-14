//! One validation rule at construction and reuse; no market calculation.
use super::*;
const SCRATCH_BYTES: usize = 4096;
pub(super) fn intent(
    r: &BarrierRequest,
    c: &AnalysisReadContext,
) -> Result<(UnixMicros, usize), InputReason> {
    let bytes = r
        .input
        .requested_owned_bytes()
        .and_then(|n| {
            n.checked_add(
                std::mem::size_of::<BarrierRequest>()
                    + std::mem::size_of::<BarrierIntent>()
                    + 32
                    + SCRATCH_BYTES,
            )
        })
        .and_then(|n| n.checked_add(r.policy_version.capacity()))
        .ok_or(InputReason::Capacity)?;
    if bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
        return Err(InputReason::Capacity);
    }
    if r.schema_version != 1
        || r.input.schema_version != 1
        || r.input.measurement_schema_version
            != v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION
    {
        return Err(InputReason::UnsupportedSchema);
    }
    if !Arc::ptr_eq(&r.input.settings, &c.settings) {
        return Err(InputReason::ForeignSettings);
    }
    if r.policy_version != PAYOFF_POLICY_VERSION {
        return Err(InputReason::WrongDefinition);
    }
    if r.horizon
        != (ForecastHorizon::ElapsedTime {
            duration_us: c.settings.candidate().operation_horizon_us,
        })
    {
        return Err(InputReason::WrongHorizon);
    }
    let origin = r.input.assessed_at_us;
    let deadline = origin
        .checked_add(c.settings.candidate().operation_horizon_us)
        .ok_or(InputReason::OutOfRange)?;
    if c.as_of_us < origin {
        return Err(InputReason::FutureInput);
    }
    if c.as_of_us >= deadline
        || r.expires_at_us <= origin
        || r.expires_at_us < c.as_of_us
        || r.expires_at_us > deadline
    {
        return Err(InputReason::Stale);
    }
    let policy = c.settings.operation_profile().policy;
    if r.expires_at_us
        > origin
            .checked_add(policy.profile_expiry_us)
            .ok_or(InputReason::OutOfRange)?
        || deadline - origin > policy.max_holding_us
    {
        return Err(InputReason::WrongHorizon);
    }
    if !r.target_distance_bps.is_finite() || !r.stop_distance_bps.is_finite() {
        return Err(InputReason::NonFinite);
    }
    if r.target_distance_bps <= 0.
        || r.stop_distance_bps <= 0.
        || (r.side == BarrierSide::Long && r.stop_distance_bps >= 10000.)
        || (r.side == BarrierSide::Short && r.target_distance_bps >= 10000.)
    {
        return Err(InputReason::OutOfRange);
    }
    reference::validate(&r.input, c, r.expires_at_us)?;
    Ok((deadline, bytes))
}
pub(super) fn report_bytes(
    i: Option<&Arc<BarrierIntent>>,
    s: &SharedSettingsSnapshot,
) -> Option<usize> {
    let n = if let Some(i) = i {
        i.requested_bytes()
    } else {
        s.requested_allocation_bytes()?.checked_add(SCRATCH_BYTES)?
    };
    n.checked_add(std::mem::size_of::<PayoffAuthoritySnapshot>() + 16)
}
