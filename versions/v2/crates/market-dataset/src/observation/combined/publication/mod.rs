//! Conditional observed-publication verification, never online authority.
use super::{
    ReplayLimitation as L, SemanticOutcome as O, SemanticReplayLocation as Location, input::Inputs,
    origins::FamilyOutcome,
};
use std::sync::Arc;
use v2_market_observation::{MetricSnapshot, ObservationSnapshot};
use v2_runtime_core::SharedSettingsSnapshot;
mod executed;
mod loss;
mod open_interest;
mod reference;
mod support;

/// Full immutable observed root; Settings remain the same complete shared Arc.
#[derive(Clone, Debug)]
pub struct MarketPublicationContext {
    pub observed: Arc<ObservationSnapshot>,
}
/// Independent proof results; a missing mark cannot erase OI quantity evidence.
#[derive(Clone, Debug, PartialEq)]
pub struct MarketPublicationReplay {
    pub basis: O<MetricSnapshot>,
    pub premium: O<MetricSnapshot>,
    pub oi_relative: O<MetricSnapshot>,
    pub oi_marked: O<MetricSnapshot>,
    pub rpi_quantity: O<MetricSnapshot>,
    pub rpi_share: O<MetricSnapshot>,
    origins: [Option<Location>; 6],
}
impl MarketPublicationReplay {
    fn missing() -> Self {
        Self {
            basis: O::RecordedOnly(L::MissingPublicationContext),
            premium: O::RecordedOnly(L::MissingPublicationContext),
            oi_relative: O::RecordedOnly(L::MissingPublicationContext),
            oi_marked: O::RecordedOnly(L::MissingPublicationContext),
            rpi_quantity: O::RecordedOnly(L::MissingPublicationContext),
            rpi_share: O::RecordedOnly(L::MissingPublicationContext),
            origins: [None; 6],
        }
    }
}
pub(super) fn replay(
    inputs: &Inputs,
    settings: &SharedSettingsSnapshot,
    context: Option<&MarketPublicationContext>,
) -> MarketPublicationReplay {
    let Some(context) = context else {
        return MarketPublicationReplay::missing();
    };
    let root = &context.observed;
    let Some(gates) = root.publication_qualification.as_ref() else {
        return MarketPublicationReplay::missing();
    };
    if gates.schema_version != v2_market_observation::PUBLICATION_QUALIFICATION_SCHEMA
        || gates.data_class != v2_market_observation::DataClass::QualityMetadata
    {
        return MarketPublicationReplay::missing();
    }
    let values = if root.settings_revision != settings.revision()
        || root.settings_fingerprint != settings.fingerprint()
        || root.schema_version != v2_market_observation::OBSERVATION_SCHEMA_VERSION
    {
        std::array::from_fn(|_| {
            FamilyOutcome::diverged(
                super::outcome::error(
                    "publication/Settings",
                    "observed root differs from complete Settings/schema",
                ),
                None,
            )
        })
    } else {
        [
            reference::verify(inputs, settings, root, false),
            reference::verify(inputs, settings, root, true),
            open_interest::verify(inputs, settings, root, false),
            open_interest::verify(inputs, settings, root, true),
            executed::verify(inputs, settings, root, false),
            executed::verify(inputs, settings, root, true),
        ]
    };
    let origins = values.each_ref().map(|x| x.location);
    let [basis, premium, relative, marked, quantity, share] = values;
    MarketPublicationReplay {
        basis: basis.outcome,
        premium: premium.outcome,
        oi_relative: relative.outcome,
        oi_marked: marked.outcome,
        rpi_quantity: quantity.outcome,
        rpi_share: share.outcome,
        origins,
    }
}

pub(super) fn report(
    result: &MarketPublicationReplay,
    diagnostics: &mut super::origins::DiagnosticsBuilder<'_>,
) {
    use super::SemanticReplayStage as S;
    for (index, (stage, outcome)) in [
        (S::BasisPublication, &result.basis),
        (S::PremiumPublication, &result.premium),
        (S::OiRelativePublication, &result.oi_relative),
        (S::OiMarkedPublication, &result.oi_marked),
        (S::RpiQuantityPublication, &result.rpi_quantity),
        (S::RpiSharePublication, &result.rpi_share),
    ]
    .into_iter()
    .enumerate()
    {
        diagnostics.report(stage, outcome, result.origins[index]);
    }
}
#[cfg(test)]
mod edges_spec;
#[cfg(test)]
mod fixture;
#[cfg(test)]
mod loss_spec;
#[cfg(test)]
mod spec;
