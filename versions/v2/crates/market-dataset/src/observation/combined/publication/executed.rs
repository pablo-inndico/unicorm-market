use super::super::{SemanticReplayLocation as Location, input::Inputs};
use super::{
    L, O,
    loss::{self, Dependency},
    support::*,
};
use crate::observation::RecordedInputKind as Kind;
use v2_market_observation::*;
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) fn verify(
    inputs: &Inputs,
    settings: &SharedSettingsSnapshot,
    root: &ObservationSnapshot,
    share: bool,
) -> Proof {
    let run = || -> Checked<Proof> {
        let Some(gate) = root
            .publication_qualification
            .as_ref()
            .and_then(|q| q.executed_trade)
        else {
            return unknown(L::MissingPublicationContext);
        };
        let Some(id) = gate.input else {
            return unknown(L::MissingColdPrefix);
        };
        let metric_id = if share {
            MetricId::RpiExecutedShare
        } else {
            MetricId::RpiExecutedQuantity
        };
        let mut saved = root
            .metrics
            .iter()
            .filter(|m| m.identity.metric == metric_id);
        let Some(expected) = saved.next().copied() else {
            return Ok(O::Absent.into());
        };
        if saved.next().is_some() {
            return diverged(
                "publication/executed-trade/metric-identity",
                "duplicate published metric identity",
                None,
            );
        }
        let dep = Dependency {
            sample: id,
            kind: Kind::RichTrade,
        };
        loss::check(
            inputs,
            &[dep],
            root.published_at_us,
            gate.trade.current && !gate.trade.lost,
            true,
        )?;
        let result = super::super::executed::reconstruct_selected(
            inputs.capture(ObservationFamily::ExecutedTrade),
            settings,
            id,
            root.published_at_us,
        );
        let location = result
            .record_index
            .map(|record_index| Location::Observation {
                family: ObservationFamily::ExecutedTrade,
                record_index,
            });
        let actual = match result.outcome {
            O::Reconstructed(value) => value,
            O::RecordedOnly(why) => return unknown(why),
            O::Diverged(error) => return Err(Proof::diverged(error, location)),
            _ => return unknown(L::MissingColdPrefix),
        };
        if actual.last_input != id {
            return diverged(
                "publication/executed-trade/selected-input",
                "reconstructed prefix does not end at selected input",
                location,
            );
        }
        let mut metric = if share {
            actual.latest.share
        } else {
            actual.latest.quantity
        };
        if gate.owner_stale[usize::from(share)] {
            metric.availability = ObservationAvailability::Stale;
            metric.limitations.insert(LimitationCode::StaleInput);
        }
        gate.trade.apply(&mut metric);
        Ok(finish(
            metric,
            expected,
            if share {
                "publication/executed-trade/share"
            } else {
                "publication/executed-trade/quantity"
            },
            location,
        ))
    };
    run().unwrap_or_else(|error| error)
}
