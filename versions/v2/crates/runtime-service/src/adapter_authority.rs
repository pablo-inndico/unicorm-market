use std::time::Duration;

use v2_market_data_binance::{
    AdapterConfig, FuturesMarketFamily, FuturesStreamRoute, OpenInterestConfig, SpotAdapterConfig,
    Subscription as AdapterSubscription,
};
use v2_runtime_core::{BookDepth, FuturesEvidenceSubscription, MarketSubscription};

use crate::RuntimeState;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MarketAdapterAuthority {
    pub(crate) futures_public_config: Option<AdapterConfig>,
    pub(crate) futures_market_config: Option<AdapterConfig>,
    pub(crate) spot_config: Option<SpotAdapterConfig>,
    pub(crate) open_interest_config: Option<OpenInterestConfig>,
    /// Retained only as Settings provenance; transport always bootstraps L1000.
    pub(crate) book_view_depth: BookDepth,
    pub(crate) source_revision: u64,
    pub(crate) source_fingerprint: u64,
}

pub(crate) fn market_adapter_authority(state: &RuntimeState) -> Option<MarketAdapterAuthority> {
    let snapshot = state.runtime.applied_settings_snapshot()?;
    let applied = snapshot.candidate();
    let mut subscriptions = applied
        .subscriptions
        .iter()
        .filter_map(base_subscription)
        .collect::<Vec<_>>();
    for subscription in &applied.futures_evidence_subscriptions {
        if let Some(subscription) = evidence_subscription(subscription)
            && !subscriptions.contains(&subscription)
        {
            subscriptions.push(subscription);
        }
    }

    let futures_public_config = route_config(
        FuturesStreamRoute::Public,
        &subscriptions,
        applied.pair().as_str(),
        applied.reconnect_limit,
        applied.recovery_backoff_us,
        snapshot.revision(),
        snapshot.fingerprint(),
    );
    let futures_market_config = route_config(
        FuturesStreamRoute::Market,
        &subscriptions,
        applied.pair().as_str(),
        applied.reconnect_limit,
        applied.recovery_backoff_us,
        snapshot.revision(),
        snapshot.fingerprint(),
    );
    let spot_config = (!applied.spot_evidence_subscriptions.is_empty()).then(|| {
        let mut config = SpotAdapterConfig::btcusdt();
        config.symbol = applied.pair().as_str().to_owned();
        config.reconnect_limit = applied.reconnect_limit;
        config.reconnect_backoff = Duration::from_micros(applied.recovery_backoff_us);
        config.source_revision = snapshot.revision();
        config.source_fingerprint = snapshot.fingerprint();
        #[cfg(feature = "direction-measure")]
        {
            config.stream_silence = crate::operation_binding::installed_spot_silence();
        }
        config
    });
    let open_interest_config = applied
        .futures_evidence_subscriptions
        .contains(&FuturesEvidenceSubscription::OpenInterest)
        .then(|| {
            let mut config = OpenInterestConfig::btcusdt();
            config.symbol = applied.pair().as_str().to_owned();
            config.cadence = Duration::from_micros(applied.open_interest_poll_us);
            config.source_revision = snapshot.revision();
            config.source_fingerprint = snapshot.fingerprint();
            config
        });
    Some(MarketAdapterAuthority {
        futures_public_config,
        futures_market_config,
        spot_config,
        open_interest_config,
        book_view_depth: applied.book_depth,
        source_revision: snapshot.revision(),
        source_fingerprint: snapshot.fingerprint(),
    })
}

fn route_config(
    route: FuturesStreamRoute,
    subscriptions: &[AdapterSubscription],
    symbol: &str,
    reconnect_limit: u32,
    recovery_backoff_us: u64,
    source_revision: u64,
    source_fingerprint: u64,
) -> Option<AdapterConfig> {
    let mut config = match route {
        FuturesStreamRoute::Public => AdapterConfig::btcusdt(),
        FuturesStreamRoute::Market => AdapterConfig::btcusdt_market(),
    };
    config.subscriptions = subscriptions
        .iter()
        .copied()
        .filter(|subscription| subscription.route() == route)
        .collect();
    if config.subscriptions.is_empty() {
        return None;
    }
    config.symbol = symbol.to_owned();
    config.pair = symbol.to_owned();
    config.market_family = FuturesMarketFamily::UsdM;
    config.reconnect_limit = reconnect_limit;
    config.reconnect_backoff = Duration::from_micros(recovery_backoff_us);
    config.source_revision = source_revision;
    config.source_fingerprint = source_fingerprint;
    #[cfg(feature = "direction-measure")]
    {
        config.stream_silence = crate::operation_binding::installed_stream_silence();
    }
    // The market idle bound is only sound while markPrice@1s keeps it ticking.
    if route == FuturesStreamRoute::Market
        && !config
            .subscriptions
            .contains(&AdapterSubscription::MarkPrice)
    {
        config.stream_idle_limit = None;
    }
    Some(config)
}

fn base_subscription(value: &MarketSubscription) -> Option<AdapterSubscription> {
    match value {
        MarketSubscription::Trades => Some(AdapterSubscription::Trades),
        MarketSubscription::Depth => Some(AdapterSubscription::Depth),
        MarketSubscription::MarkPrice | MarketSubscription::Funding => {
            Some(AdapterSubscription::MarkPrice)
        }
        MarketSubscription::OpenInterest => None,
    }
}

fn evidence_subscription(value: &FuturesEvidenceSubscription) -> Option<AdapterSubscription> {
    match value {
        FuturesEvidenceSubscription::AggressorTrades => Some(AdapterSubscription::Trades),
        FuturesEvidenceSubscription::MarkIndexFunding => Some(AdapterSubscription::MarkPrice),
        FuturesEvidenceSubscription::OpenInterest => None,
        FuturesEvidenceSubscription::Liquidations => Some(AdapterSubscription::Liquidations),
    }
}

#[cfg(test)]
#[path = "adapter_authority_spec.rs"]
mod spec;
