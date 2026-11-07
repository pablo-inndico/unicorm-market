use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    OPEN_INTEREST_STATE_SCHEMA_VERSION, OpenInterestContinuationState as State,
    OpenInterestStateError as Error, quality,
};
use crate::{
    CurrentOpenInterestView, LimitationCode, LimitationSet, MarketFamily, MetricSnapshot,
    ObservationAvailability as Availability, OpenInterestPolicy, OpenInterestReducer,
    ProviderSampleIdentity, SourceRoute,
};

fn check(valid: bool, path: &'static str) -> Result<(), Error> {
    if valid { Ok(()) } else { Err(Error { path }) }
}

pub(super) fn validate(
    state: &State,
    settings: &SharedSettingsSnapshot,
    cut: u64,
) -> Result<(), Error> {
    check(
        state.schema_version == OPEN_INTEREST_STATE_SCHEMA_VERSION,
        "schema_version",
    )?;
    check(
        state.settings_revision == settings.revision()
            && state.settings_fingerprint == settings.fingerprint(),
        "settings",
    )?;
    let c = settings.candidate();
    check(
        state.policy
            == OpenInterestPolicy {
                freshness_us: c.open_interest_freshness_us,
                max_join_skew_us: c.max_cross_source_skew_us,
                metric_window_us: c.open_interest_poll_us,
            },
        "policy",
    )?;
    if let Some(current) = state.current {
        check(
            current.open_interest_base.is_finite()
                && current.open_interest_base >= 0.0
                && current.requested_cadence_us > 0
                && current.observed_cadence_us != Some(0)
                && quality::known(current.limitations)
                && identity(
                    current.identity,
                    SourceRoute::CurrentOpenInterest,
                    settings,
                    cut,
                ),
            "current",
        )?;
    }
    if let Some((mark, price)) = state.selected_mark {
        check(
            price.is_finite()
                && price > 0.0
                && identity(mark, SourceRoute::MarkPrice, settings, cut),
            "selected_mark",
        )?;
    }
    let snapshot = state.snapshot;
    let empty = OpenInterestReducer::new(state.policy)
        .map_err(|_| Error { path: "policy" })?
        .snapshot();
    check(
        snapshot.schema_version == empty.schema_version,
        "snapshot.schema_version",
    )?;
    check(
        equal_current(state.current, snapshot.current),
        "snapshot.current",
    )?;
    check(
        metric(snapshot.relative_change, empty.relative_change, cut, true),
        "snapshot.relative_change",
    )?;
    check(
        metric(
            snapshot.marked_quote_amount,
            empty.marked_quote_amount,
            cut,
            false,
        ),
        "snapshot.marked_quote_amount",
    )?;
    if let Some(current) = state.current {
        check(
            snapshot.relative_change.observed_at_us == current.identity.receive_time_us,
            "snapshot.relative_change",
        )?;
    } else {
        check(
            snapshot.relative_change == empty.relative_change
                && snapshot.marked_quote_amount == empty.marked_quote_amount
                && snapshot.relative_inputs.is_none()
                && snapshot.marked_inputs.is_none(),
            "snapshot.metrics_without_current",
        )?;
    }
    relative_inputs(state, settings, cut)?;
    marked_inputs(state, settings, cut)?;
    check(
        quality::current(snapshot.current_quality, cut),
        "snapshot.current_quality",
    )?;
    check(quality::history(snapshot.history, cut), "snapshot.history")
}

fn identity(
    value: ProviderSampleIdentity,
    route: SourceRoute,
    settings: &SharedSettingsSnapshot,
    cut: u64,
) -> bool {
    let source = value.source;
    source.market_family == MarketFamily::UsdM
        && source.route == route
        && source.pair.as_str() == settings.pair().as_str()
        && source.source_generation > 0
        && source.settings_revision == settings.revision()
        && source.settings_fingerprint == settings.fingerprint()
        && value.event_time_us <= value.receive_time_us
        && value.receive_time_us <= cut
}

fn equal_current(
    left: Option<CurrentOpenInterestView>,
    right: Option<CurrentOpenInterestView>,
) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => {
            left == right && left.open_interest_base.to_bits() == right.open_interest_base.to_bits()
        }
        (None, None) => true,
        _ => false,
    }
}

fn metric(value: MetricSnapshot, empty: MetricSnapshot, cut: u64, relative: bool) -> bool {
    value.identity == empty.identity
        && value.observed_at_us <= cut
        && quality::known(value.limitations)
        && value
            .value
            .is_none_or(|v| v.is_finite() && v >= if relative { -1.0 } else { 0.0 })
        && match value.availability {
            Availability::Authoritative => value.value.is_some(),
            Availability::Stale => relative || value.value.is_none(),
            Availability::Warming | Availability::Unavailable => value.value.is_none(),
            Availability::Partial => false,
        }
}

fn relative_inputs(
    state: &State,
    settings: &SharedSettingsSnapshot,
    cut: u64,
) -> Result<(), Error> {
    let snapshot = state.snapshot;
    check(relative_shape(state), "snapshot.relative_change")?;
    let Some(inputs) = snapshot.relative_inputs else {
        return check(
            snapshot.relative_change.value.is_none()
                && matches!(
                    snapshot.relative_change.availability,
                    Availability::Warming | Availability::Stale
                ),
            "snapshot.relative_inputs",
        );
    };
    let Some(previous) = inputs.previous else {
        return Err(Error {
            path: "snapshot.relative_inputs",
        });
    };
    check(
        state
            .current
            .is_some_and(|current| current.identity == inputs.current)
            && inputs.mark.is_none()
            && snapshot.relative_change.availability != Availability::Warming
            && identity(
                inputs.current,
                SourceRoute::CurrentOpenInterest,
                settings,
                cut,
            )
            && identity(previous, SourceRoute::CurrentOpenInterest, settings, cut)
            && previous.source.source_generation == inputs.current.source.source_generation
            && previous.provider_sequence < inputs.current.provider_sequence
            && previous.receive_time_us < inputs.current.receive_time_us,
        "snapshot.relative_inputs",
    )
}

fn marked_inputs(state: &State, settings: &SharedSettingsSnapshot, cut: u64) -> Result<(), Error> {
    let snapshot = state.snapshot;
    if let Some(inputs) = snapshot.marked_inputs {
        let Some(mark) = inputs.mark else {
            return Err(Error {
                path: "snapshot.marked_inputs",
            });
        };
        check(
            inputs.previous.is_none()
                && identity(
                    inputs.current,
                    SourceRoute::CurrentOpenInterest,
                    settings,
                    cut,
                )
                && identity(mark, SourceRoute::MarkPrice, settings, cut),
            "snapshot.marked_inputs",
        )?;
    } else {
        check(
            snapshot.marked_quote_amount.value.is_none(),
            "snapshot.marked_inputs",
        )?;
    }
    // Disposable fixed-size scratch state, never recursive restore or copied
    // back. Reuse the ACTUAL branch at its stored assessment (including backward
    // time); the export cut is only the separate causal upper bound.
    let mut probe = OpenInterestReducer {
        policy: state.policy,
        current: state.current,
        mark: state.selected_mark,
        snapshot,
    };
    probe.refresh(snapshot.marked_quote_amount.observed_at_us);
    let expected = probe.snapshot();
    check(
        expected.marked_quote_amount == snapshot.marked_quote_amount
            && expected.marked_quote_amount.value.map(f64::to_bits)
                == snapshot.marked_quote_amount.value.map(f64::to_bits),
        "snapshot.marked_quote_amount",
    )?;
    // Overflow retains the candidate's old inputs: generic shape above checks
    // them, but scratch equality cannot authenticate their historical origin.
    check(
        expected.marked_inputs == snapshot.marked_inputs,
        "snapshot.marked_inputs",
    )
}

fn relative_shape(state: &State) -> bool {
    let value = state.snapshot.relative_change;
    let has_inputs = state.snapshot.relative_inputs.is_some();
    let current = state
        .current
        .map_or(LimitationSet::default(), |v| v.limitations);
    let stale = LimitationSet::from_codes([LimitationCode::StaleInput]);
    let zero = LimitationSet::from_codes([LimitationCode::ZeroDenominator]);
    let overflow = LimitationSet::from_codes([LimitationCode::ArithmeticOverflow]);
    let mut current_stale = current;
    current_stale.insert(LimitationCode::StaleInput);
    let mut zero_stale = zero;
    zero_stale.insert(LimitationCode::StaleInput);
    let mut overflow_stale = overflow;
    overflow_stale.insert(LimitationCode::StaleInput);
    match (value.availability, value.value.is_some(), has_inputs) {
        (Availability::Warming, false, false) => value.limitations.is_empty(),
        (Availability::Authoritative, true, true) => value.limitations == current,
        (Availability::Unavailable, false, true) => {
            value.limitations == zero || value.limitations == overflow
        }
        (Availability::Stale, true, true) => value.limitations == current_stale,
        (Availability::Stale, false, false) => value.limitations == stale,
        (Availability::Stale, false, true) => {
            value.limitations == zero_stale || value.limitations == overflow_stale
        }
        _ => false,
    }
}
