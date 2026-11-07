use super::RpiShellState;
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
                FormulaId::RpiExecutedQuantityV2,
                MeasurementUnit::BaseQuantity,
            ),
            (
                pair[1],
                MetricId::RpiExecutedShare,
                FormulaId::RpiExecutedShareV2,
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
        bind_nonempty_domain(s, pair)?;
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

/// Cold consistency check; preserve the older cache of an empty reset domain.
fn bind_nonempty_domain(
    s: &RpiShellState,
    [quantity, share]: [MetricSnapshot; 2],
) -> Result<(), ShellStateError> {
    let Some(h) = s.domain.filter(|h| h.retained_samples > 0) else {
        return Ok(());
    };
    use LimitationCode::{
        ArithmeticOverflow, MissingNonRpiQuantity, ReducerCapacityLoss, StaleInput, ZeroDenominator,
    };
    ensure(
        quantity.observed_at_us == h.last_receive_time_us
            && s.coverage.is_some_and(|c| {
                c.retained_samples == h.retained_samples && c.complete_samples == h.covered_non_rpi
            }),
        "rpi.cache.domain_coverage",
    )?;
    let mut limits = LimitationSet::from_codes(
        [
            (h.missing_non_rpi > 0).then_some(MissingNonRpiQuantity),
            (h.last_receive_time_us < h.capacity_loss_until_us).then_some(ReducerCapacityLoss),
            (h.last_receive_time_us < h.overflow_until_us
                || h.arithmetic_gaps > 0
                || h.arithmetic_invalid)
                .then_some(ArithmeticOverflow),
        ]
        .into_iter()
        .flatten(),
    );
    let exact = limits.is_empty();
    let expected_quantity = exact.then_some(h.rpi_quantity);
    let expected_share =
        (exact && h.total_quantity > 0.0).then(|| h.rpi_quantity / h.total_quantity);
    if quantity.limitations.contains(StaleInput) {
        limits.insert(StaleInput);
    }
    let mut share_limits = limits;
    if exact && h.total_quantity == 0.0 {
        share_limits.insert(ZeroDenominator);
    }
    ensure(
        quantity.limitations == limits
            && share.limitations == share_limits
            && quantity.value.map(f64::to_bits) == expected_quantity.map(f64::to_bits)
            && share.value.map(f64::to_bits) == expected_share.map(f64::to_bits),
        "rpi.cache.domain_values",
    )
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
