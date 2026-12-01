use super::super::{SemanticReplayLocation as Location, input::Inputs};
use super::{
    L, O,
    loss::{self, Dependency},
    support::*,
};
use crate::observation::{ObservationRecord, RecordedInputKind as Kind};
use v2_market_observation::*;
use v2_runtime_core::SharedSettingsSnapshot;

fn policy(settings: &SharedSettingsSnapshot) -> OpenInterestPolicy {
    OpenInterestPolicy {
        freshness_us: settings.candidate().open_interest_freshness_us,
        max_join_skew_us: settings.candidate().max_cross_source_skew_us,
        metric_window_us: settings.candidate().open_interest_poll_us,
    }
}
fn applied(row: &ObservationRecord, p: OpenInterestPolicy, location: Location) -> Checked<u64> {
    let Some(c) = row.open_interest.as_ref() else {
        return unknown(L::MissingReducerContext);
    };
    if c.freshness_us != p.freshness_us
        || c.max_join_skew_us != p.max_join_skew_us
        || c.metric_window_us != p.metric_window_us
    {
        return diverged(
            "publication/open-interest/policy",
            "selected O1 policy differs from complete Settings",
            Some(location),
        );
    }
    if !matches!(
        c.outcome,
        OpenInterestApplyOutcome::Applied | OpenInterestApplyOutcome::ResetGeneration
    ) || row.metrics.len() != 2
    {
        return unknown(L::MissingReducerContext);
    }
    if !crate::observation::metric_codec::validate_metrics(
        row.observation.payload,
        row.observation.header.sample,
        &row.metrics,
    ) || !crate::observation::open_interest::context_is_valid(
        row.observation.payload,
        row.observation.header.sample,
        &row.metrics,
        Some(**c),
    ) {
        return diverged(
            "publication/open-interest/context",
            "selected O1 metric/input contract is invalid",
            Some(location),
        );
    }
    let at = row.metrics[1].observed_at_us;
    if at < row.observation.header.sample.receive_time_us {
        return diverged(
            "publication/open-interest/clock",
            "current input precedes its actual application",
            Some(location),
        );
    }
    Ok(at)
}
pub(super) fn verify(
    inputs: &Inputs,
    settings: &SharedSettingsSnapshot,
    root: &ObservationSnapshot,
    marked: bool,
) -> Proof {
    let run = || -> Checked<Proof> {
        let Some(observed) = root.open_interest else {
            return Ok(O::Absent.into());
        };
        let Some(gate) = root
            .publication_qualification
            .as_ref()
            .and_then(|q| q.open_interest)
        else {
            return unknown(L::MissingPublicationContext);
        };
        let Some(current) = observed.current else {
            return unknown(L::MissingReducerContext);
        };
        let owner = observed.marked_quote_amount.observed_at_us;
        let p = policy(settings);
        let (row, location) = selected(
            inputs,
            settings,
            current.identity,
            Kind::Ordinary,
            None,
            owner,
            root.published_at_us,
        )?;
        let application = applied(row, p, location)?;
        if application > owner {
            return diverged(
                "publication/open-interest/clock",
                "observed owner assessment precedes selected current application",
                Some(location),
            );
        }
        let mut reducer = OpenInterestReducer::new(p).expect("validated Settings");
        if observed.schema_version != reducer.snapshot().schema_version {
            return unknown(L::MissingReducerContext);
        }
        let mut deps = vec![Dependency {
            sample: current.identity,
            kind: Kind::Ordinary,
        }];
        if !marked {
            if observed.relative_inputs != row.open_interest.as_ref().unwrap().relative_inputs {
                return diverged(
                    "publication/open-interest/relative-inputs",
                    "observed relative selection differs from its accepted O1 application",
                    Some(location),
                );
            }
            if let Some(previous) = observed.relative_inputs.and_then(|x| x.previous) {
                let (before, origin) = selected(
                    inputs,
                    settings,
                    previous,
                    Kind::Ordinary,
                    None,
                    application,
                    root.published_at_us,
                )?;
                let assessment = applied(before, p, origin)?;
                if assessment > application {
                    return diverged(
                        "publication/open-interest/previous/clock",
                        "previous OI application is after current application",
                        Some(origin),
                    );
                }
                reducer.apply(before.observation, assessment);
                deps.push(Dependency {
                    sample: previous,
                    kind: Kind::Ordinary,
                });
            }
        }
        reducer.apply(row.observation, application);
        let raw = reducer.snapshot();
        if raw.current != Some(current)
            || raw.current.unwrap().open_interest_base.to_bits()
                != current.open_interest_base.to_bits()
        {
            return diverged(
                "publication/open-interest/current",
                "observed current provider fields differ from captured input",
                Some(location),
            );
        }
        if !marked
            && (raw.relative_change != row.metrics[0]
                || raw.relative_change.value.map(f64::to_bits)
                    != row.metrics[0].value.map(f64::to_bits)
                || raw.relative_inputs != observed.relative_inputs)
        {
            return diverged(
                "publication/open-interest/relative-application",
                "recomputed selected relative application diverged",
                Some(location),
            );
        }
        if marked {
            if let Some(join) = observed.marked_inputs {
                if join.current != current.identity || join.previous.is_some() {
                    return diverged(
                        "publication/open-interest/marked-inputs",
                        "marked selection has an invalid current/previous role",
                        Some(location),
                    );
                }
                let Some(mark) = join.mark else {
                    return unknown(L::MissingColdPrefix);
                };
                let (mark_row, origin) = selected(
                    inputs,
                    settings,
                    mark,
                    Kind::Ordinary,
                    None,
                    owner,
                    root.published_at_us,
                )?;
                let known = row
                    .open_interest
                    .as_ref()
                    .unwrap()
                    .marked_inputs
                    .and_then(|x| x.mark);
                if let Some(known) = known {
                    let (known_row, known_origin) = selected(
                        inputs,
                        settings,
                        known,
                        Kind::Ordinary,
                        None,
                        application,
                        root.published_at_us,
                    )?;
                    if reducer.apply(known_row.observation, application)
                        != OpenInterestApplyOutcome::Applied
                    {
                        return diverged(
                            "publication/open-interest/known-mark",
                            "captured current mark cannot be applied",
                            Some(known_origin),
                        );
                    }
                } else if !row.metrics[1]
                    .limitations
                    .contains(LimitationCode::MissingReferencePrice)
                {
                    return unknown(L::MissingColdPrefix);
                }
                if known.is_some_and(|known| {
                    known.source.source_generation > mark.source.source_generation
                }) {
                    return diverged(
                        "publication/open-interest/mark-floor",
                        "selected terminal mark was already retired at current application",
                        Some(origin),
                    );
                }
                if known != Some(mark)
                    && reducer.apply(mark_row.observation, owner)
                        != OpenInterestApplyOutcome::Applied
                {
                    return diverged(
                        "publication/open-interest/mark-order",
                        "selected terminal mark is rejected by the existing reducer order",
                        Some(origin),
                    );
                }
                deps.push(Dependency {
                    sample: mark,
                    kind: Kind::Ordinary,
                });
            } else if !observed
                .marked_quote_amount
                .limitations
                .contains(LimitationCode::MissingReferencePrice)
                || !row.metrics[1]
                    .limitations
                    .contains(LimitationCode::MissingReferencePrice)
            {
                return unknown(L::MissingColdPrefix);
            }
        }
        reducer.refresh(owner);
        let raw = reducer.snapshot();
        if marked && raw.marked_inputs != observed.marked_inputs {
            return diverged(
                "publication/open-interest/marked-inputs",
                "recomputed terminal mark join diverged",
                Some(location),
            );
        }
        let current_gate = if marked {
            gate.marked_current
        } else {
            gate.relative_current
        };
        loss::check(inputs, &deps, root.published_at_us, current_gate, false)?;
        let mut actual = if marked {
            raw.marked_quote_amount
        } else {
            raw.relative_change
        };
        gate.apply(&mut actual, marked);
        let expected = if marked {
            observed.marked_quote_amount
        } else {
            observed.relative_change
        };
        Ok(finish(
            actual,
            expected,
            if marked {
                "publication/open-interest/marked"
            } else {
                "publication/open-interest/relative"
            },
            Some(location),
        ))
    };
    run().unwrap_or_else(|error| error)
}
