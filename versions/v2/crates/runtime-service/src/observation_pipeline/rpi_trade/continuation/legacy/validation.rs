use super::{LegacyRpiHeader as Header, LegacyRpiShellState as RpiShellState};
use crate::observation_pipeline::shell_state::{ShellStateError, ensure, metric, scope};
use v2_market_observation::{
    FormulaId, LimitationCode, LimitationSet, MetricId, MetricSnapshot, ObservationAvailability,
};
use v2_runtime_core::{MeasurementUnit, SharedSettingsSnapshot};

pub(super) fn state(
    s: &RpiShellState,
    expected: &SharedSettingsSnapshot,
    cut: u64,
) -> Result<(), ShellStateError> {
    ensure(
        s.schema_version == RpiShellState::SCHEMA_VERSION,
        "rpi.schema",
    )?;
    scope(&s.settings, expected)?;
    let policy = &expected.candidate().observation_policy;
    let capacity = policy
        .high_rate_queue_capacity
        .checked_mul(32)
        .filter(|n| policy.executed_trade_bridge && *n > 0);
    ensure(
        s.domain.is_some() == capacity.is_some(),
        "rpi.domain.presence",
    )?;
    ensure(
        s.latest.is_some() == s.coverage.is_some(),
        "rpi.cache.presence",
    )?;
    ensure(
        s.domain.is_none_or(|h| h.retained_samples == 0) || s.latest.is_some(),
        "rpi.cache.nonempty_domain",
    )?;
    if capacity.is_none() {
        ensure(s.latest.is_none() && s.generation == 0, "rpi.disabled")?;
    }
    if let Some(c) = s.coverage {
        ensure(
            c.retained_samples > 0
                && c.complete_samples <= c.retained_samples
                && capacity.is_some_and(|n| c.retained_samples <= n),
            "rpi.coverage",
        )?;
    }
    if let Some(pair) = s.latest {
        for (m, id, formula, unit) in [
            (
                pair[0],
                MetricId::RpiExecutedQuantity,
                FormulaId::RpiExecutedQuantityV1,
                MeasurementUnit::BaseQuantity,
            ),
            (
                pair[1],
                MetricId::RpiExecutedShare,
                FormulaId::RpiExecutedShareV1,
                MeasurementUnit::Fraction,
            ),
        ] {
            metric(&m, cut)?;
            ensure(
                m.identity.metric == id
                    && m.identity.formula == formula
                    && m.identity.unit == unit
                    && m.identity.window_us
                        == expected
                            .candidate()
                            .operation_profile()
                            .policy
                            .fast_window_us,
                "rpi.metric.identity",
            )?;
            ensure(
                m.value
                    .is_none_or(|v| v >= 0.0 && (id != MetricId::RpiExecutedShare || v <= 1.0)),
                "rpi.metric.domain",
            )?;
        }
        ensure(
            pair[0].observed_at_us > 0 && pair[0].observed_at_us == pair[1].observed_at_us,
            "rpi.cache.time",
        )?;
        cache_shape(pair)?;
        if pair[0]
            .limitations
            .contains(LimitationCode::MissingNonRpiQuantity)
        {
            ensure(
                s.coverage
                    .is_some_and(|c| c.complete_samples < c.retained_samples),
                "rpi.cache.missing_coverage",
            )?;
        }
    }
    Ok(())
}

fn cache_shape([quantity, share]: [MetricSnapshot; 2]) -> Result<(), ShellStateError> {
    use LimitationCode::{
        ArithmeticOverflow, MissingNonRpiQuantity, ReducerCapacityLoss, StaleInput, ZeroDenominator,
    };
    use ObservationAvailability::{Authoritative, Partial, Stale};
    ensure(
        quantity.limitations.iter().all(|c| {
            matches!(
                c,
                ArithmeticOverflow | MissingNonRpiQuantity | ReducerCapacityLoss | StaleInput
            )
        }),
        "rpi.cache.limitations",
    )?;
    let shared =
        LimitationSet::from_codes(share.limitations.iter().filter(|c| *c != ZeroDenominator));
    ensure(
        shared == quantity.limitations,
        "rpi.cache.shared_limitations",
    )?;
    let partial = quantity.limitations.iter().any(|c| c != StaleInput);
    let zero = share.limitations.contains(ZeroDenominator);
    let stale = quantity.limitations.contains(StaleInput);
    ensure(!zero || !partial, "rpi.cache.zero")?;
    ensure(
        quantity.value.is_some() != partial && share.value.is_some() == (!partial && !zero),
        "rpi.cache.values",
    )?;
    ensure(
        quantity.availability
            == if stale {
                Stale
            } else if partial {
                Partial
            } else {
                Authoritative
            }
            && share.availability
                == if stale {
                    Stale
                } else if partial || zero {
                    Partial
                } else {
                    Authoritative
                },
        "rpi.cache.availability",
    )
}

use v2_market_observation::RpiContinuationError as Error;

fn header_ensure(valid: bool, path: &'static str) -> Result<(), Error> {
    if valid {
        Ok(())
    } else {
        Err(Error::Invalid(path))
    }
}
pub(super) fn header(h: &Header, s: &SharedSettingsSnapshot, cut: u64) -> Result<(), Error> {
    if h.capacity > 262_144 {
        return Err(Error::Unsupported);
    }
    header_ensure(h.schema_version == Header::SCHEMA_VERSION, "schema")?;
    header_ensure(
        h.settings_revision == s.revision()
            && h.settings_fingerprint == s.fingerprint()
            && h.pair.as_str() == s.pair().as_str(),
        "settings",
    )?;
    header_ensure(
        s.candidate()
            .observation_policy
            .high_rate_queue_capacity
            .checked_mul(32)
            == Some(h.capacity)
            && h.capacity > 0
            && h.window_us > 0
            && h.window_us == s.candidate().operation_profile().policy.fast_window_us,
        "policy",
    )?;
    header_ensure(
        h.retained_samples <= h.capacity
            && h.missing_non_rpi
                .checked_add(h.covered_non_rpi)
                .is_some_and(|n| n <= h.retained_samples),
        "counts",
    )?;
    header_ensure(
        h.last_receive_time_us <= cut
            && h.last_sequence
                .is_none_or(|n| n > 0 && n >= h.retained_samples as u64),
        "watermarks",
    )?;
    header_ensure(
        h.total_quantity.is_finite()
            && h.total_quantity >= 0.0
            && h.rpi_quantity.is_finite()
            && h.rpi_quantity >= 0.0,
        "accumulators",
    )?;
    // Only validate the fraction actually published by the existing snapshot.
    let partial = h.missing_non_rpi > 0
        || h.last_receive_time_us < h.capacity_loss_until_us
        || h.last_receive_time_us < h.overflow_until_us;
    if !partial && h.total_quantity > 0.0 {
        let fraction = h.rpi_quantity / h.total_quantity;
        header_ensure(
            fraction.is_finite() && (0.0..=1.0).contains(&fraction),
            "share",
        )?;
    }
    let empty = h.retained_samples == 0;
    header_ensure(
        empty == h.last_sequence.is_none() && empty == (h.last_receive_time_us == 0),
        "empty",
    )?;
    if empty {
        header_ensure(
            h.total_quantity.to_bits() == 0
                && h.rpi_quantity.to_bits() == 0
                && h.missing_non_rpi == 0
                && h.covered_non_rpi == 0
                && h.capacity_loss_until_us == 0
                && h.overflow_until_us == 0,
            "empty.scalars",
        )?;
    }
    let upper = h.last_receive_time_us.saturating_add(h.window_us);
    header_ensure(
        h.capacity_loss_until_us <= upper && h.overflow_until_us <= upper,
        "deadlines",
    )
}
