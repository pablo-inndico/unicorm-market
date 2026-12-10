use super::{
    ReplayLimitation as L, SemanticOutcome as O, SemanticReplayLocation,
    input::Inputs,
    origins::{FamilyOutcome, family_origin, map_origin},
    outcome::error,
};
use crate::observation::{
    ObservationRecord, ObservationRecorderSet,
    liquidation::replay_loaded_capture_located,
    open_interest::replay::causal::{self, CausalOiReplay},
    reference::replay_reference_located,
};
use std::path::Path;
use v2_market_observation::{
    ObservationFamily as F, OpenInterestObservationSnapshot, ReferenceObservationSnapshot,
    liquidation::LiquidationWindowView,
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) fn reference(
    inputs: &Inputs,
    at: u64,
    settings: &SharedSettingsSnapshot,
) -> FamilyOutcome<ReferenceObservationSnapshot> {
    let (rows, locations) = row_map(inputs, false, |r| {
        r.reference.is_some()
            || (r.observation.header.sample.source.market_family
                != v2_market_observation::MarketFamily::CoinM
                && crate::observation::reference::payload_is_compatible(r.observation.payload))
    });
    if let Some((index, row)) = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            !bound(r, settings)
                || r.reference.as_ref().is_some_and(|c| {
                    c.stale_after_us != settings.candidate().stale_after_us
                        || c.max_cross_source_skew_us
                            != settings.candidate().max_cross_source_skew_us
                })
        })
        .min_by_key(|(_, r)| r.namespaced_causal_order())
    {
        return FamilyOutcome::diverged(settings_error("reference", row), Some(locations[index]));
    }
    if rows.iter().any(|r| r.reference.is_none()) {
        return O::RecordedOnly(L::MissingReducerContext).into();
    }
    let result = replay_reference_located(&rows, Some(at));
    let mut location = None;
    let outcome = match result {
        Err(e) => {
            location = map_origin(e.origin, &locations, F::ReferencePrice);
            O::Diverged(error(e.error.first_divergent_input, e.error.reason))
        }
        Ok(_)
            if [
                F::ReferencePrice,
                F::ExecutedTrade,
                F::FundingPolicy,
                F::ProviderBasis,
            ]
            .into_iter()
            .any(|f| inputs.has_loss(f)) =>
        {
            O::RecordedOnly(L::UnresolvedLossScope)
        }
        Ok(Some(snapshot)) => O::Reconstructed(snapshot),
        Ok(None)
            if [F::ReferencePrice, F::FundingPolicy, F::ProviderBasis]
                .into_iter()
                .any(|f| !inputs.capture(f).records.is_empty()) =>
        {
            O::RecordedOnly(L::MissingReducerContext)
        }
        Ok(None) => O::Absent,
    };
    FamilyOutcome { outcome, location }
}

pub(super) fn open_interest(
    inputs: &Inputs,
    at: u64,
    explicit: bool,
    settings: &SharedSettingsSnapshot,
) -> FamilyOutcome<OpenInterestObservationSnapshot> {
    let (rows, locations) = row_map(inputs, true, |_| true);
    if let Some((index, row)) = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            let relevant = r.open_interest.is_some()
                || matches!(
                    r.observation.header.family,
                    F::CurrentOpenInterest | F::HistoricalOpenInterest | F::ReferencePrice
                );
            relevant
                && (!bound(r, settings)
                    || r.open_interest.as_ref().is_some_and(|c| {
                        c.freshness_us != settings.candidate().open_interest_freshness_us
                            || c.max_join_skew_us != settings.candidate().max_cross_source_skew_us
                            || c.metric_window_us != settings.candidate().open_interest_poll_us
                    }))
        })
        .min_by_key(|(_, r)| r.namespaced_causal_order())
    {
        return FamilyOutcome::diverged(
            settings_error("open-interest", row),
            Some(locations[index]),
        );
    }
    let result = causal::replay(&rows, inputs.historical_audit(), at, explicit, settings);
    let mut location = None;
    let outcome = match result {
        Err(e) => {
            location = map_origin(e.origin, &locations, F::HistoricalOpenInterest);
            O::Diverged(error(e.error.first_divergent_input, e.error.reason))
        }
        Ok(_) if inputs.has_loss(F::CurrentOpenInterest) || inputs.has_loss(F::ReferencePrice) => {
            O::RecordedOnly(L::UnresolvedLossScope)
        }
        Ok(CausalOiReplay::MissingContext) => O::RecordedOnly(L::MissingReducerContext),
        Ok(CausalOiReplay::MissingSelectedInput) => O::RecordedOnly(L::MissingColdPrefix),
        Ok(CausalOiReplay::Verified {
            terminal_known: false,
            ..
        }) => O::RecordedOnly(L::RecordedAssessmentOnly),
        Ok(CausalOiReplay::Verified {
            snapshot: Some(snapshot),
            ..
        }) => O::Reconstructed(*snapshot),
        Ok(CausalOiReplay::Verified { snapshot: None, .. })
            if [F::CurrentOpenInterest, F::HistoricalOpenInterest]
                .into_iter()
                .any(|f| !inputs.capture(f).records.is_empty() || inputs.has_loss(f)) =>
        {
            O::RecordedOnly(L::MissingReducerContext)
        }
        Ok(CausalOiReplay::Verified { snapshot: None, .. }) => O::Absent,
    };
    FamilyOutcome { outcome, location }
}

pub(super) fn bound(row: &ObservationRecord, settings: &SharedSettingsSnapshot) -> bool {
    let source = row.observation.header.sample.source;
    source.pair.as_str() == settings.pair().as_str()
        && source.settings_revision == settings.revision()
        && source.settings_fingerprint == settings.fingerprint()
}

fn settings_error(owner: &str, row: &ObservationRecord) -> crate::ObservationReplayError {
    let sample = row.observation.header.sample;
    error(
        format!(
            "{owner}/generation-{}/sequence-{}/settings",
            sample.source.source_generation, sample.provider_sequence
        ),
        "recorded pair or policy differs from complete replay Settings",
    )
}

pub(super) fn liquidation(
    inputs: &Inputs,
    root: &Path,
    settings: &SharedSettingsSnapshot,
) -> FamilyOutcome<LiquidationWindowView> {
    let family = F::ForcedLiquidation;
    let data = inputs.capture(family);
    let path = ObservationRecorderSet::family_root(
        root,
        settings.revision(),
        settings.fingerprint(),
        &inputs.id,
        family,
    );
    let mut location = None;
    let outcome = match replay_loaded_capture_located(data, settings, &path) {
        Ok(Some(view)) => O::Reconstructed(view),
        Ok(None) if !data.records.is_empty() => O::RecordedOnly(L::MissingReducerContext),
        Ok(None) => O::Absent,
        Err(e) => {
            location = family_origin(e.origin, family);
            O::Diverged(error(e.error.first_divergent_input, e.error.reason))
        }
    };
    FamilyOutcome { outcome, location }
}

fn row_map(
    inputs: &Inputs,
    recorded_order: bool,
    select: impl Fn(&ObservationRecord) -> bool,
) -> (Vec<ObservationRecord>, Vec<SemanticReplayLocation>) {
    let (mut rows, mut locations) = (Vec::new(), Vec::new());
    for (family, data) in &inputs.captures {
        let mut emit = |index: usize| {
            let row = &data.records[index];
            if select(row) {
                rows.push(row.clone());
                locations.push(SemanticReplayLocation::Observation {
                    family: *family,
                    record_index: index,
                });
            }
        };
        if recorded_order
            && let Some((_, permutation)) =
                inputs.oi_recorded_order.iter().find(|(f, _)| f == family)
        {
            for &index in permutation {
                emit(index);
            }
        } else {
            for index in 0..data.records.len() {
                emit(index);
            }
        }
    }
    (rows, locations)
}
