use super::super::{SemanticReplayLocation as Location, input::Inputs};
use super::{
    L, O,
    loss::{self, Dependency},
    support::*,
};
use v2_market_observation::*;
use v2_runtime_core::SharedSettingsSnapshot;

fn fact(
    inputs: &Inputs,
    settings: &SharedSettingsSnapshot,
    expected: Option<(ReferenceFact, ReferenceAdmission)>,
    owner: u64,
    root: u64,
    deps: &mut Vec<Dependency>,
    location: &mut Option<Location>,
) -> Checked<Option<ReferenceFact>> {
    let Some((expected, admission)) = expected else {
        return Ok(None);
    };
    let id = expected.identity();
    let family = if id.source.route == SourceRoute::MarkPrice {
        ObservationFamily::ReferencePrice
    } else {
        ObservationFamily::ExecutedTrade
    };
    let candidates = inputs
        .capture(family)
        .records
        .iter()
        .filter(|r| {
            r.observation.header.sample == id
                && r.reference
                    .as_ref()
                    .is_some_and(|c| c.admission == admission)
        })
        .collect::<Vec<_>>();
    if candidates.len() != 1 {
        return unknown(L::MissingReducerContext);
    }
    let k = kind(candidates[0]);
    let (row, origin) = selected(inputs, settings, id, k, Some(admission), owner, root)?;
    *location = Some(origin);
    let context = row.reference.as_ref().unwrap();
    if context.stale_after_us != settings.candidate().stale_after_us
        || context.max_cross_source_skew_us != settings.candidate().max_cross_source_skew_us
        || admission.admission_time_us > owner
        || admission.admission_time_us < id.receive_time_us
    {
        return diverged(
            "publication/reference/policy-or-admission",
            "selected reference context differs from its Settings/owner clock",
            *location,
        );
    }
    let Some(batch) = ReferenceFactBatch::from_observation(&row.observation) else {
        return unknown(L::MissingReducerContext);
    };
    let actual = batch
        .iter()
        .copied()
        .find(|actual| std::mem::discriminant(actual) == std::mem::discriminant(&expected));
    let Some(actual) = actual else {
        return unknown(L::MissingReducerContext);
    };
    let exact = match (actual, expected) {
        (ReferenceFact::SpotTrade(a), ReferenceFact::SpotTrade(b)) => {
            a == b
                && a.price.to_bits() == b.price.to_bits()
                && a.quantity.to_bits() == b.quantity.to_bits()
        }
        (ReferenceFact::PerpetualTrade(a), ReferenceFact::PerpetualTrade(b)) => {
            a == b
                && a.price.to_bits() == b.price.to_bits()
                && a.quantity.to_bits() == b.quantity.to_bits()
        }
        (ReferenceFact::Mark(a), ReferenceFact::Mark(b)) => {
            a == b && a.price.to_bits() == b.price.to_bits()
        }
        (ReferenceFact::Index(a), ReferenceFact::Index(b)) => {
            a == b && a.price.to_bits() == b.price.to_bits()
        }
        _ => false,
    };
    if !exact {
        return diverged(
            "publication/reference/selected-fact",
            "observed selected fact differs from captured provider input",
            *location,
        );
    }
    deps.push(Dependency {
        sample: id,
        kind: k,
    });
    Ok(Some(actual))
}

pub(super) fn verify(
    inputs: &Inputs,
    settings: &SharedSettingsSnapshot,
    root: &ObservationSnapshot,
    premium: bool,
) -> Proof {
    let run = || -> Checked<Proof> {
        let Some(observed) = root.reference else {
            return Ok(O::Absent.into());
        };
        let Some(gate) = root
            .publication_qualification
            .as_ref()
            .and_then(|q| q.reference)
        else {
            return unknown(L::MissingPublicationContext);
        };
        let owner = observed.published_at_us;
        if observed.settings_revision != settings.revision()
            || observed.settings_fingerprint != settings.fingerprint()
            || observed.schema_version != REFERENCE_OBSERVATION_SNAPSHOT_SCHEMA_VERSION
        {
            return diverged(
                "publication/reference/Settings",
                "observed Reference header differs from complete Settings",
                None,
            );
        }
        if owner > root.published_at_us {
            return diverged(
                "publication/reference/clock",
                "owner assessment follows root publication",
                None,
            );
        }
        let policy = DivergencePolicy::new(
            settings.candidate().stale_after_us,
            settings.candidate().max_cross_source_skew_us,
        )
        .expect("validated Settings");
        let mut deps = Vec::with_capacity(2);
        let mut location = None;
        let actual = if premium {
            let mark = fact(
                inputs,
                settings,
                observed
                    .mark
                    .map(|v| (ReferenceFact::Mark(v.fact), v.admission)),
                owner,
                root.published_at_us,
                &mut deps,
                &mut location,
            )?;
            let index = fact(
                inputs,
                settings,
                observed
                    .index
                    .map(|v| (ReferenceFact::Index(v.fact), v.admission)),
                owner,
                root.published_at_us,
                &mut deps,
                &mut location,
            )?;
            let mark = mark.map(|x| match x {
                ReferenceFact::Mark(v) => v,
                _ => unreachable!(),
            });
            let index = index.map(|x| match x {
                ReferenceFact::Index(v) => v,
                _ => unreachable!(),
            });
            loss::check(
                inputs,
                &deps,
                root.published_at_us,
                gate.premium_current,
                false,
            )?;
            let mut actual =
                MarkIndexPremiumReducer::new(policy).assess(mark.as_ref(), index.as_ref(), owner);
            if !gate.premium_current {
                suppress_point(&mut actual.metric, false)
            }
            actual
        } else {
            let spot = fact(
                inputs,
                settings,
                observed
                    .spot_trade
                    .map(|v| (ReferenceFact::SpotTrade(v.fact), v.admission)),
                owner,
                root.published_at_us,
                &mut deps,
                &mut location,
            )?;
            let perp = fact(
                inputs,
                settings,
                observed
                    .perpetual_trade
                    .map(|v| (ReferenceFact::PerpetualTrade(v.fact), v.admission)),
                owner,
                root.published_at_us,
                &mut deps,
                &mut location,
            )?;
            let spot = spot.map(|x| match x {
                ReferenceFact::SpotTrade(v) => v,
                _ => unreachable!(),
            });
            let perp = perp.map(|x| match x {
                ReferenceFact::PerpetualTrade(v) => v,
                _ => unreachable!(),
            });
            loss::check(
                inputs,
                &deps,
                root.published_at_us,
                gate.basis.current && !gate.basis.lost,
                true,
            )?;
            let mut actual =
                SpotPerpetualBasisReducer::new(policy).assess(spot.as_ref(), perp.as_ref(), owner);
            gate.basis.apply(&mut actual.metric);
            actual
        };
        let expected = if premium {
            observed.mark_index_premium
        } else {
            observed.spot_perpetual_basis
        };
        if actual.reference_input != expected.reference_input
            || actual.comparison_input != expected.comparison_input
        {
            return diverged(
                "publication/reference/inputs",
                "derived selected input identities diverged",
                location,
            );
        }
        Ok(finish(
            actual.metric,
            expected.metric,
            if premium {
                "publication/reference/premium"
            } else {
                "publication/reference/basis"
            },
            location,
        ))
    };
    run().unwrap_or_else(|error| error)
}
