use super::super::{
    SemanticReplayLocation as Location, input::Inputs, origins::FamilyOutcome, outcome::error,
};
use super::{L, O};
use crate::observation::{ObservationRecord, RecordedInputKind as Kind};
use v2_market_observation::*;
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) type Proof = FamilyOutcome<MetricSnapshot>;
pub(super) type Checked<T> = Result<T, Proof>;

pub(super) fn unknown<T>(why: L) -> Checked<T> {
    Err(O::RecordedOnly(why).into())
}
pub(super) fn diverged<T>(path: &str, why: &str, location: Option<Location>) -> Checked<T> {
    Err(Proof::diverged(error(path, why), location))
}
pub(super) fn finish(
    value: MetricSnapshot,
    expected: MetricSnapshot,
    path: &str,
    location: Option<Location>,
) -> Proof {
    if value == expected && value.value.map(f64::to_bits) == expected.value.map(f64::to_bits) {
        O::ConditionalPublication(value).into()
    } else {
        Proof::diverged(
            error(path, "recomputed publication metric diverged"),
            location,
        )
    }
}
pub(super) fn kind(row: &ObservationRecord) -> Kind {
    if matches!(
        row.observation.payload,
        ObservationPayload::ExecutedTradeRpi { .. }
    ) {
        Kind::RichTrade
    } else if row.observation.header.data_class == DataClass::QualityMetadata {
        Kind::Quality
    } else {
        Kind::Ordinary
    }
}
/// Exact selected identity and namespace, with availability separate from assessment.
pub(super) fn selected<'a>(
    inputs: &'a Inputs,
    settings: &SharedSettingsSnapshot,
    id: ProviderSampleIdentity,
    k: Kind,
    admission: Option<ReferenceAdmission>,
    owner: u64,
    root: u64,
) -> Checked<(&'a ObservationRecord, Location)> {
    let family = match id.source.route {
        SourceRoute::SpotPublicTrade | SourceRoute::FuturesPublicTrade => {
            ObservationFamily::ExecutedTrade
        }
        SourceRoute::MarkPrice => ObservationFamily::ReferencePrice,
        SourceRoute::CurrentOpenInterest => ObservationFamily::CurrentOpenInterest,
        _ => return unknown(L::MissingReducerContext),
    };
    let mut found = inputs
        .capture(family)
        .records
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            r.observation.header.sample == id
                && kind(r) == k
                && admission.is_none_or(|a| r.reference.as_ref().is_some_and(|c| c.admission == a))
        });
    let Some((index, row)) = found.next() else {
        return unknown(L::MissingColdPrefix);
    };
    if found.next().is_some() {
        return unknown(L::MissingColdPrefix);
    }
    let location = Some(Location::Observation {
        family,
        record_index: index,
    });
    if !super::super::families::bound(row, settings) {
        return diverged(
            "publication/selected/Settings",
            "selected input differs from complete Settings",
            location,
        );
    }
    if id.receive_time_us > owner
        || owner > root
        || crate::observation::replay::assessment::record_availability(row).0 > root
    {
        return diverged(
            "publication/selected/clock",
            "selected evidence is unavailable at the declared owner/root clocks",
            location,
        );
    }
    if row.input_context.is_none() {
        return unknown(L::MissingReducerContext);
    }
    Ok((
        row,
        Location::Observation {
            family,
            record_index: index,
        },
    ))
}
