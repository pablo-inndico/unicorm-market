use super::{ReplayLimitation as L, SemanticOutcome as O};
use crate::observation::ObservationFamilyCapture;
use v2_market_observation::{ProviderSampleIdentity, RpiExecutedSnapshot};
use v2_runtime_core::SharedSettingsSnapshot;

/// Recomputed arithmetic only; this does not certify live transport currency.
#[derive(Clone, Debug, PartialEq)]
pub struct ExecutedTradeReplay {
    pub latest: RpiExecutedSnapshot,
    pub last_input: ProviderSampleIdentity,
    pub application_ordinal: u64,
}

pub(super) fn reconstruct_located(
    data: &ObservationFamilyCapture,
    settings: &SharedSettingsSnapshot,
) -> super::origins::LocatedOutcome<ExecutedTradeReplay> {
    let mut record_index = None;
    let outcome = reconstruct_inner(data, settings, &mut record_index, None);
    if !matches!(outcome, O::Diverged(_)) {
        record_index = None;
    }
    super::origins::LocatedOutcome {
        outcome,
        record_index,
    }
}

/// Reconstruct only the observed material prefix; legacy full-capture policy stays intact.
pub(super) fn reconstruct_selected(
    data: &ObservationFamilyCapture,
    settings: &SharedSettingsSnapshot,
    input: ProviderSampleIdentity,
    published_at_us: u64,
) -> super::origins::LocatedOutcome<ExecutedTradeReplay> {
    let mut record_index = None;
    let outcome = reconstruct_inner(
        data,
        settings,
        &mut record_index,
        Some((input, published_at_us)),
    );
    super::origins::LocatedOutcome {
        outcome,
        record_index,
    }
}

#[cfg(test)]
pub(super) fn reconstruct(
    data: &ObservationFamilyCapture,
    settings: &SharedSettingsSnapshot,
) -> O<ExecutedTradeReplay> {
    reconstruct_located(data, settings).outcome
}

fn reconstruct_inner(
    data: &ObservationFamilyCapture,
    settings: &SharedSettingsSnapshot,
    record_index: &mut Option<usize>,
    selection: Option<(ProviderSampleIdentity, u64)>,
) -> O<ExecutedTradeReplay> {
    use super::outcome::error;
    use crate::observation::{RecordedInputKind as K, RecordedRpiOutcome as R};
    use v2_market_observation::{
        BoundedReducer, IdentityProvenance as P, MarketFamily as M, ObservationPayload,
        RpiExecutedReducer, RpiExecutedTrade, RpiReducerOutcome, SourceRoute,
    };
    if selection.is_none()
        && (data.lineage_overflow != 0
            || data.losses.iter().any(|loss| {
                loss.source_scope.is_none_or(|scope| {
                    scope.source.market_family == M::UsdM
                        && scope.source.pair.as_str() == settings.pair().as_str()
                        && scope.source.settings_revision == settings.revision()
                        && scope.source.settings_fingerprint == settings.fingerprint()
                        && matches!(scope.kind, K::RichTrade | K::RouteOnly)
                })
            }))
    {
        return O::RecordedOnly(L::UnresolvedLossScope);
    }
    if data.records.is_empty() {
        return O::Absent;
    }
    let mut rows = data
        .records
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            let source = row.observation.header.sample.source;
            source.market_family == M::UsdM
                && source.route == SourceRoute::FuturesPublicTrade
                && source.provenance != P::CompatibilityRoute
                && matches!(
                    row.observation.payload,
                    ObservationPayload::ExecutedTradeRpi { .. }
                )
        })
        .collect::<Vec<_>>();
    if let Some((input, _)) = selection {
        let selected = rows
            .iter()
            .filter(|(_, row)| row.observation.header.sample == input)
            .collect::<Vec<_>>();
        if selected.len() != 1 {
            return O::RecordedOnly(L::MissingColdPrefix);
        }
        let Some(target) = selected[0]
            .1
            .input_context
            .as_ref()
            .and_then(|c| c.rpi)
            .and_then(|c| c.application_ordinal)
        else {
            return O::RecordedOnly(L::MissingColdPrefix);
        };
        rows.retain(|(_, row)| {
            row.observation.header.sample.source.source_generation == input.source.source_generation
                && row
                    .input_context
                    .as_ref()
                    .and_then(|c| c.rpi)
                    .and_then(|c| c.application_ordinal)
                    .is_none_or(|ordinal| ordinal <= target)
        });
    }
    if rows.is_empty()
        || rows
            .iter()
            .any(|(_, row)| row.input_context.as_ref().and_then(|c| c.rpi).is_none())
    {
        return O::RecordedOnly(L::MissingReducerContext);
    }
    if rows.iter().any(|(_, row)| {
        row.input_context
            .as_ref()
            .unwrap()
            .rpi
            .unwrap()
            .application_ordinal
            .is_none()
    }) {
        return O::RecordedOnly(L::MissingColdPrefix);
    }
    rows.sort_by_key(|(_, row)| {
        (
            row.observation.header.sample.source.source_generation,
            row.input_context
                .as_ref()
                .unwrap()
                .rpi
                .unwrap()
                .application_ordinal,
        )
    });
    let window = settings.operation_profile().policy.fast_window_us;
    let Some(capacity) = settings
        .candidate()
        .observation_policy
        .high_rate_queue_capacity
        .checked_mul(32)
    else {
        return O::Diverged(error(
            "executed-trade/Settings/capacity",
            "RPI capacity overflow",
        ));
    };
    let Some(mut reducer) = RpiExecutedReducer::new(window, capacity) else {
        return O::Diverged(error(
            "executed-trade/Settings",
            "invalid RPI reducer policy",
        ));
    };
    let (mut generation, mut ordinal, mut result) = (0, 0_u64, None);
    for (index, row) in rows {
        *record_index = Some(index);
        let sample = row.observation.header.sample;
        if selection.is_some_and(|(_, root)| {
            crate::observation::replay::assessment::record_availability(row).0 > root
        }) {
            return O::Diverged(error(
                "publication/executed-trade/availability",
                "selected prefix evidence is after observed publication",
            ));
        }
        let context = row.input_context.as_ref().unwrap().rpi.unwrap();
        let actual_ordinal = context.application_ordinal.unwrap();
        let path = format!(
            "executed-trade/generation-{}/ordinal-{actual_ordinal}",
            sample.source.source_generation
        );
        if let Err(reason) = crate::observation::input_context::validate(row) {
            return O::Diverged(error(format!("{path}/context"), reason));
        }
        if !settings
            .candidate()
            .observation_policy
            .executed_trade_bridge
            || !super::families::bound(row, settings)
            || context.window_us != window
            || context.capacity != capacity
        {
            return O::Diverged(error(
                format!("{path}/Settings"),
                "recorded RPI policy or input differs from complete Settings",
            ));
        }
        if sample.source.source_generation != generation {
            generation = sample.source.source_generation;
            reducer.reset();
            ordinal = 0;
        }
        if ordinal.checked_add(1) != Some(actual_ordinal) {
            return O::RecordedOnly(L::MissingColdPrefix);
        }
        let ObservationPayload::ExecutedTradeRpi {
            total_quantity,
            non_rpi_quantity,
            ..
        } = row.observation.payload
        else {
            unreachable!()
        };
        let outcome = reducer.apply(RpiExecutedTrade {
            sequence: sample.provider_sequence,
            receive_time_us: sample.receive_time_us,
            total_quantity,
            non_rpi_quantity,
        });
        let expected = match outcome {
            RpiReducerOutcome::Applied => R::Applied,
            RpiReducerOutcome::AppliedOverflow => R::AppliedOverflow,
            _ => {
                return O::Diverged(error(
                    format!("{path}/outcome"),
                    "recorded success rejected by actual RPI reducer",
                ));
            }
        };
        if context.outcome != expected {
            return O::Diverged(error(
                format!("{path}/outcome"),
                "RPI application outcome diverged",
            ));
        }
        let snapshot = reducer.snapshot();
        for (index, expected) in [snapshot.quantity, snapshot.share].into_iter().enumerate() {
            let actual = row.metrics[index];
            if actual != expected
                || actual.value.map(f64::to_bits) != expected.value.map(f64::to_bits)
            {
                return O::Diverged(error(
                    format!("{path}/metric-{index}"),
                    "recomputed RPI metric diverged",
                ));
            }
        }
        ordinal = actual_ordinal;
        result = Some(ExecutedTradeReplay {
            latest: snapshot,
            last_input: sample,
            application_ordinal: ordinal,
        });
    }
    result.map_or(O::Absent, O::Reconstructed)
}

#[cfg(test)]
#[path = "executed_spec.rs"]
mod spec;
