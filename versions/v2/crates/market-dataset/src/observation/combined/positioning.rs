use super::{
    ReplayLimitation as L, SemanticOutcome as O, SemanticReplayRequest,
    input::Inputs,
    origins::{FamilyOutcome, family_origin},
    outcome::error,
};
use crate::observation::*;
use v2_market_observation::{
    ObservationFamily as F,
    positioning::{
        change_qualification::QualifiedGlobalAccountChangeSnapshot,
        top_account::change_qualification::QualifiedTopTraderAccountChangeSnapshot,
        top_position::change_qualification::QualifiedTopTraderPositionChangeSnapshot,
    },
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) struct PositioningReplay {
    pub global_account: FamilyOutcome<QualifiedGlobalAccountChangeSnapshot>,
    pub top_account: FamilyOutcome<QualifiedTopTraderAccountChangeSnapshot>,
    pub top_position: FamilyOutcome<QualifiedTopTraderPositionChangeSnapshot>,
    pub global_account_publication: FamilyOutcome<QualifiedGlobalAccountChangeSnapshot>,
    pub top_account_publication: FamilyOutcome<TopTraderAccountPublicationReplay>,
    pub top_position_publication: FamilyOutcome<TopTraderPositionPublicationReplay>,
}

// Dispatch only; state transitions and comparisons stay in the existing owners.
macro_rules! owner {
    ($name:ident, $family:ident, $context:ident, $target:ident, $replay:path, $result:ty) => {
        fn $name(
            inputs: &Inputs,
            settings: &SharedSettingsSnapshot,
            at: u64,
        ) -> FamilyOutcome<$result> {
            let data = inputs.capture(F::$family);
            if inputs.has_loss(F::$family) {
                return O::RecordedOnly(L::UnresolvedLossScope).into();
            }
            if data.records.is_empty() {
                return O::Absent.into();
            }
            if data.records.iter().any(|r| r.$context.is_none()) {
                return O::RecordedOnly(L::MissingReducerContext).into();
            }
            let last = data
                .records
                .iter()
                .max_by_key(|r| {
                    (
                        r.observation.header.sample.source.source_generation,
                        r.$context.as_ref().expect("checked").application_ordinal,
                    )
                })
                .expect("nonempty");
            let target = $target {
                assessed_at_us: at,
                source_generation: last.observation.header.sample.source.source_generation,
                application_ordinal: Some(
                    last.$context.as_ref().expect("checked").application_ordinal,
                ),
            };
            match $replay(data, settings.clone(), target) {
                Ok(pair) => O::checked(Ok(pair.map(|(_, change)| change))).into(),
                Err(e) => FamilyOutcome::diverged(
                    error(e.error.first_divergent_input, e.error.reason),
                    family_origin(e.origin, F::$family),
                ),
            }
        }
    };
}

owner!(
    global,
    GlobalAccountRatio,
    global_account_change,
    GlobalAccountReplayTarget,
    crate::observation::positioning_replay::replay_global_account_pair_located,
    QualifiedGlobalAccountChangeSnapshot
);
owner!(
    account,
    TopTraderAccountRatio,
    top_account_change,
    TopTraderAccountReplayTarget,
    crate::observation::top_account_replay::replay_top_account_pair_located,
    QualifiedTopTraderAccountChangeSnapshot
);
owner!(
    position,
    TopTraderPositionRatio,
    top_position_change,
    TopTraderPositionReplayTarget,
    crate::observation::top_position_replay::replay_top_position_pair_located,
    QualifiedTopTraderPositionChangeSnapshot
);

pub(super) fn replay(
    inputs: &Inputs,
    settings: &SharedSettingsSnapshot,
    at: u64,
    request: &SemanticReplayRequest,
) -> PositioningReplay {
    PositioningReplay {
        global_account: global(inputs, settings, at),
        top_account: account(inputs, settings, at),
        top_position: position(inputs, settings, at),
        global_account_publication: global_publication(inputs, settings, request),
        top_account_publication: account_publication(inputs, settings, request),
        top_position_publication: position_publication(inputs, settings, request),
    }
}

fn absent_publication<T>(inputs: &Inputs, family: F) -> FamilyOutcome<T> {
    if inputs.capture(family).records.is_empty() && !inputs.has_loss(family) {
        O::Absent.into()
    } else {
        O::RecordedOnly(L::MissingPublicationContext).into()
    }
}

fn global_publication(
    inputs: &Inputs,
    settings: &SharedSettingsSnapshot,
    request: &SemanticReplayRequest,
) -> FamilyOutcome<QualifiedGlobalAccountChangeSnapshot> {
    let Some(context) = request.global_account.as_ref() else {
        return absent_publication(inputs, F::GlobalAccountRatio);
    };
    let target = GlobalAccountReplayTarget {
        assessed_at_us: context.raw.assessed_at_us,
        source_generation: context.raw.source_generation,
        application_ordinal: context.application_ordinal,
    };
    match crate::observation::positioning_publication_replay::replay_global_account_publication_located(
        inputs.capture(F::GlobalAccountRatio),
        settings.clone(),
        target,
        Some(context),
    ) {
        Ok(Some(value)) => O::ConditionalPublication(value).into(),
        Ok(None) => O::RecordedOnly(L::MissingReducerContext).into(),
        Err(e) => FamilyOutcome::diverged(error(e.error.first_divergent_input, e.error.reason), family_origin(e.origin, F::GlobalAccountRatio)),
    }
}

fn account_publication(
    inputs: &Inputs,
    settings: &SharedSettingsSnapshot,
    request: &SemanticReplayRequest,
) -> FamilyOutcome<TopTraderAccountPublicationReplay> {
    let Some(context) = request.top_account.as_ref() else {
        return absent_publication(inputs, F::TopTraderAccountRatio);
    };
    let target = TopTraderAccountReplayTarget {
        assessed_at_us: context.publication.raw.assessed_at_us,
        source_generation: context.publication.raw.source_generation,
        application_ordinal: context.publication.change.application_ordinal,
    };
    match crate::observation::top_account_publication_replay::replay_top_account_publication_located(
        inputs.capture(F::TopTraderAccountRatio),
        settings.clone(),
        target,
        Some(context),
    ) {
        Ok(value) => O::ConditionalPublication(value).into(),
        Err(e) => FamilyOutcome::diverged(
            error(e.error.first_divergent_input, e.error.reason),
            family_origin(e.origin, F::TopTraderAccountRatio),
        ),
    }
}

fn position_publication(
    inputs: &Inputs,
    settings: &SharedSettingsSnapshot,
    request: &SemanticReplayRequest,
) -> FamilyOutcome<TopTraderPositionPublicationReplay> {
    let Some(context) = request.top_position.as_ref() else {
        return absent_publication(inputs, F::TopTraderPositionRatio);
    };
    let target = TopTraderPositionReplayTarget {
        assessed_at_us: context.publication.raw.assessed_at_us,
        source_generation: context.publication.raw.source_generation,
        application_ordinal: context.publication.change.application_ordinal,
    };
    match crate::observation::top_position_publication_replay::replay_top_position_publication_located(
        inputs.capture(F::TopTraderPositionRatio),
        settings.clone(),
        target,
        Some(context),
    ) {
        Ok(value) => O::ConditionalPublication(value).into(),
        Err(e) => FamilyOutcome::diverged(error(e.error.first_divergent_input, e.error.reason), family_origin(e.origin, F::TopTraderPositionRatio)),
    }
}
