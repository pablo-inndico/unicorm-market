//! Selected-input causal reconstruction, never authentication of live capabilities.
use super::assessment::{ReplayAssessment, replay_error};
use super::{HistoricalReplayAudit, ObservationRecord, OpenInterestReplayError};
use crate::observation::replay_origin::{LocalReplayOrigin as Origin, LocatedReplayError, locate};
use std::collections::HashMap;
use v2_market_observation::{
    DataClass, LimitationCode, MarketFamily, ObservationFamily as F, ObservationPayload as P,
    OpenInterestApplyOutcome as O, OpenInterestObservationSnapshot, PairIdentity,
    ProviderSampleIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Debug)]
pub(crate) enum CausalOiReplay {
    /// Every retained current application verifies; final mark consumption may remain unknown.
    Verified {
        snapshot: Option<Box<OpenInterestObservationSnapshot>>,
        terminal_known: bool,
    },
    MissingContext,
    MissingSelectedInput,
}
enum Plan {
    Ready {
        order: Vec<usize>,
        terminal_known: bool,
    },
    MissingContext,
    MissingSelectedInput,
}
type Key = (
    u16,
    u16,
    PairIdentity,
    u16,
    u16,
    u64,
    u64,
    u64,
    u64,
    u64,
    u64,
);
fn key(id: ProviderSampleIdentity) -> Key {
    let s = id.source;
    (
        s.venue.code(),
        s.market_family.code(),
        s.pair,
        s.route.code(),
        s.provenance.code(),
        s.source_generation,
        s.settings_revision,
        s.settings_fingerprint,
        id.provider_sequence,
        id.event_time_us,
        id.receive_time_us,
    )
}

pub(crate) fn replay(
    records: &[ObservationRecord],
    audit: HistoricalReplayAudit,
    at: u64,
    explicit: bool,
    settings: &SharedSettingsSnapshot,
) -> Result<CausalOiReplay, LocatedReplayError<OpenInterestReplayError>> {
    locate(|origin| {
        let scope = if explicit {
            ReplayAssessment::AsOf(at)
        } else {
            ReplayAssessment::FullCapture(at)
        };
        // Resolve all evidence before any missing-context disposition or planned reduction.
        let at = scope.resolve(records, &audit, origin)?;
        match prepare(records, settings, origin)? {
            Plan::MissingContext => Ok(CausalOiReplay::MissingContext),
            Plan::MissingSelectedInput => Ok(CausalOiReplay::MissingSelectedInput),
            Plan::Ready {
                order,
                terminal_known,
            } => {
                *origin = None;
                super::replay_inner(
                    records,
                    audit,
                    ReplayAssessment::Resolved(at),
                    origin,
                    Some(&order),
                )
                .map(|snapshot| CausalOiReplay::Verified {
                    snapshot: snapshot.map(Box::new),
                    terminal_known,
                })
            }
        }
    })
}
fn eligible(row: &ObservationRecord, settings: &SharedSettingsSnapshot) -> bool {
    let h = row.observation.header;
    let s = h.sample.source;
    h.schema_version == v2_market_observation::OBSERVATION_SCHEMA_VERSION
        && h.data_class == DataClass::ProviderAggregateSample
        && h.family == F::ReferencePrice
        && s.venue == VenueId::Binance
        && s.market_family == MarketFamily::UsdM
        && s.route == SourceRoute::MarkPrice
        && s.pair.as_str() == settings.pair().as_str()
        && s.settings_revision == settings.revision()
        && s.settings_fingerprint == settings.fingerprint()
        && s.source_generation > 0
        && h.sample.event_time_us <= h.sample.receive_time_us
        && matches!(row.observation.payload,P::ReferencePrice {mark_price,..} if mark_price.is_finite() && mark_price>0.0)
}
/// Exactly the OI owner's retirement predicate; no cross-role epoch equality or sequence clock.
fn advances(previous: Option<ProviderSampleIdentity>, next: ProviderSampleIdentity) -> bool {
    previous.is_none_or(|p| {
        next.source.source_generation > p.source.source_generation
            || (next.source.source_generation == p.source.source_generation
                && next.receive_time_us > p.receive_time_us
                && next.event_time_us > p.event_time_us)
    })
}
fn mark_bits(row: &ObservationRecord) -> u64 {
    let P::ReferencePrice { mark_price, .. } = row.observation.payload else {
        unreachable!("eligible mark")
    };
    mark_price.to_bits()
}
fn prepare(
    records: &[ObservationRecord],
    settings: &SharedSettingsSnapshot,
    origin: &mut Option<Origin>,
) -> Result<Plan, OpenInterestReplayError> {
    let mut marks = HashMap::<Key, (usize, &ObservationRecord, bool)>::new();
    for (index, row) in records
        .iter()
        .enumerate()
        .filter(|(_, r)| eligible(r, settings))
    {
        let id = row.observation.header.sample;
        if let Some((_, previous, ambiguous)) = marks.get_mut(&key(id)) {
            *ambiguous |= mark_bits(previous) != mark_bits(row);
        } else {
            marks.insert(key(id), (index, row, false));
        }
    }
    let mut order = Vec::with_capacity(records.len());
    let (mut mark_floor, mut current) = (None, None);
    for (index, row) in records
        .iter()
        .enumerate()
        .filter(|(_, r)| r.observation.header.family == F::CurrentOpenInterest)
    {
        *origin = Some(Origin::Record(index));
        let Some(context) = row.open_interest.as_deref() else {
            return Ok(Plan::MissingContext);
        };
        match row.observation.payload {
            P::CurrentOpenInterest { .. } if context.outcome == O::RejectedIdentity => {
                return Ok(Plan::MissingContext);
            }
            P::CurrentOpenInterest { .. }
                if current.is_none()
                    && matches!(
                        context.outcome,
                        O::ResetGeneration | O::RejectedOrder | O::RejectedGeneration
                    ) =>
            {
                return Ok(Plan::MissingSelectedInput);
            }
            P::OpenInterestSourceQuality(_) => {
                if row
                    .input_context
                    .as_ref()
                    .and_then(|c| c.quality_application)
                    .is_none()
                {
                    return Ok(Plan::MissingContext);
                }
            }
            P::CurrentOpenInterest { .. }
                if matches!(context.outcome, O::Applied | O::ResetGeneration) =>
            {
                if context
                    .relative_inputs
                    .and_then(|v| v.previous)
                    .is_some_and(|p| Some(p) != current)
                {
                    return Ok(Plan::MissingSelectedInput);
                }
                if let Some(selected) = context.marked_inputs.and_then(|v| v.mark) {
                    if mark_floor != Some(selected) {
                        if !advances(mark_floor, selected) {
                            return Err(replay_error(
                                row.observation.header.sample,
                                "selected mark belongs to a retired OI-consumer boundary",
                            ));
                        }
                        let Some(&(mark_index, _, false)) = marks.get(&key(selected)) else {
                            return Ok(Plan::MissingSelectedInput);
                        };
                        order.push(mark_index);
                        mark_floor = Some(selected);
                    }
                } else {
                    let no_mark = row.metrics.get(1).is_some_and(|m| {
                        m.limitations
                            .contains(LimitationCode::MissingReferencePrice)
                    });
                    if mark_floor.is_none() && !no_mark {
                        return Ok(Plan::MissingSelectedInput);
                    }
                    let known_absence = mark_floor.is_none() && no_mark;
                    if !marks.is_empty() && !known_absence {
                        return Ok(Plan::MissingContext);
                    }
                }
                current = Some(row.observation.header.sample);
            }
            _ => {}
        }
        order.push(index);
    }
    // History owns disjoint status fields. Preserve its own write order; no join into current metrics.
    order.extend(
        records
            .iter()
            .enumerate()
            .filter(|(_, r)| r.observation.header.family == F::HistoricalOpenInterest)
            .map(|(i, _)| i),
    );
    let terminal_known = current.is_none()
        || marks
            .values()
            .all(|(_, r, _)| !advances(mark_floor, r.observation.header.sample));
    Ok(Plan::Ready {
        order,
        terminal_known,
    })
}
