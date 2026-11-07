use v2_runtime_core::{MarketSubscription, QueueSnapshot};

use crate::RuntimeState;

/// Applied policy explanation; staged flags never replace runtime authority.
pub(crate) fn recording_reason(
    applied: Option<&v2_runtime_core::SharedSettingsSnapshot>,
    error: Option<String>,
) -> String {
    if let Some(applied) = applied
        && !applied.candidate().dataset_policy.enabled
    {
        let policy = if applied
            .candidate()
            .observation_policy
            .companion_recording_enabled
        {
            "base OFF by applied Settings; companion requested"
        } else {
            "OFF by applied Settings · memory windows"
        };
        return error.map_or_else(|| policy.to_owned(), |error| format!("{policy} · {error}"));
    }
    error.unwrap_or_else(|| "asynchronous research dataset".to_owned())
}

pub(crate) const fn view_state_label(state: v2_runtime_core::SettingsViewState) -> &'static str {
    match state {
        v2_runtime_core::SettingsViewState::Staged => "STAGED",
        v2_runtime_core::SettingsViewState::Saved => "SAVED",
        v2_runtime_core::SettingsViewState::OpenLocked => "OPEN / LOCKED",
        v2_runtime_core::SettingsViewState::Unavailable => "UNAVAILABLE",
        v2_runtime_core::SettingsViewState::ValidationError => "VALIDATION ERROR",
    }
}

pub(crate) fn empty_queue() -> QueueSnapshot {
    QueueSnapshot {
        capacity: 0,
        depth: 0,
        high_water_mark: 0,
        drops: 0,
        coalesced: 0,
        oldest_age_us: 0,
    }
}

pub(crate) fn market_reason(
    state: &RuntimeState,
    validity: v2_runtime_core::BookValidity,
) -> String {
    state
        .market_status
        .as_ref()
        .and_then(|status| status.reason.clone())
        .unwrap_or_else(|| {
            if !state.market_enabled {
                return "market ingestion disabled by operator".to_owned();
            }
            match validity {
                v2_runtime_core::BookValidity::Valid => "book valid".to_owned(),
                v2_runtime_core::BookValidity::GapDetected => {
                    "book gap detected; adapter recovery active".to_owned()
                }
                v2_runtime_core::BookValidity::Stale => "book stale".to_owned(),
                v2_runtime_core::BookValidity::Unavailable => {
                    "waiting for public market data".to_owned()
                }
            }
        })
}

pub(crate) fn futures_market_reason(
    status: Option<&v2_market_data_binance::AdapterStatus>,
) -> String {
    match status {
        Some(v2_market_data_binance::AdapterStatus {
            reason: Some(reason),
            ..
        }) => reason.clone(),
        Some(status) if status.received_events > 0 => "market stream active".to_owned(),
        Some(_) => "waiting for first Binance Futures market event".to_owned(),
        None => "waiting for Binance Futures market stream".to_owned(),
    }
}

pub(crate) fn subscriptions(state: &RuntimeState) -> String {
    subscription_list(&state.staged)
}

pub(crate) fn subscription_list(settings: &v2_runtime_core::SettingsCandidate) -> String {
    settings
        .subscriptions
        .iter()
        .map(|subscription| match subscription {
            MarketSubscription::Trades => "trades",
            MarketSubscription::Depth => "depth",
            MarketSubscription::MarkPrice => "mark-price",
            MarketSubscription::Funding => "funding",
            MarketSubscription::OpenInterest => "open-interest",
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) fn context_readiness(context: &v2_runtime_core::ContextSnapshot) -> String {
    if !context.fast.valid_book {
        "UNAVAILABLE · valid book required".to_owned()
    } else if context.fast.ready && context.slow.ready {
        "READY · fast + slow coverage".to_owned()
    } else {
        format!(
            "WARMING · fast {}bps / slow {}bps",
            context.fast.coverage_bps, context.slow.coverage_bps
        )
    }
}
