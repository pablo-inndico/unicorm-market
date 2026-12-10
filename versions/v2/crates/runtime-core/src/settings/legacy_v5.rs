//! One-way migration from the last operator-unit Settings record.

use super::support::{SETTINGS_SCHEMA_VERSION, hash_debug};
use super::{
    BookGapPolicy, CurrencyPair, DatasetPolicy, DisagreementPolicy, ExecutionMode,
    FuturesEvidenceSubscription, KillSwitch, LEGACY_MIGRATION_REASON, MarginMode, MarketType,
    MissingDataPolicy, SettingsError, SettingsSnapshot, SpotEvidenceSubscription, Venue,
};
use crate::{BookDepth, MarketSubscription, millis_to_micros, seconds_to_micros};

/// Exact V5 shape retained only to verify its original fingerprint.
#[derive(Debug)]
struct SettingsCandidate {
    pair: CurrencyPair,
    venue: Venue,
    market_type: MarketType,
    execution_mode: ExecutionMode,
    starting_capital_quote: f64,
    margin_mode: MarginMode,
    leverage: f64,
    max_notional_quote: f64,
    max_concurrent_positions: u32,
    operation_horizon_secs: u64,
    per_trade_loss_fraction: f64,
    max_exposure_fraction: f64,
    entry_fee_bps: f64,
    exit_fee_bps: f64,
    max_spread_bps: f64,
    minimum_expected_utility_bps: f64,
    kill_switch: KillSwitch,
    subscriptions: Vec<MarketSubscription>,
    book_depth: BookDepth,
    stale_after_ms: u64,
    missing_data_policy: MissingDataPolicy,
    disagreement_policy: DisagreementPolicy,
    book_gap_policy: BookGapPolicy,
    reconnect_limit: u32,
    recovery_backoff_ms: u64,
    futures_evidence_subscriptions: Vec<FuturesEvidenceSubscription>,
    spot_evidence_subscriptions: Vec<SpotEvidenceSubscription>,
    open_interest_poll_ms: u64,
    futures_freshness_ms: u64,
    spot_freshness_ms: u64,
    open_interest_freshness_ms: u64,
    liquidation_freshness_ms: u64,
    max_cross_source_skew_ms: u64,
    evidence_set_version: String,
    dataset_policy: DatasetPolicy,
}

pub(super) fn deserialize(fields: &[&str]) -> Result<SettingsSnapshot, SettingsError> {
    let u64_at = |index: usize| {
        fields[index]
            .parse::<u64>()
            .map_err(|_| SettingsError::CorruptRecord)
    };
    let f64_at = |index: usize| {
        fields[index]
            .parse::<f64>()
            .map_err(|_| SettingsError::CorruptRecord)
    };
    let legacy = SettingsCandidate {
        pair: CurrencyPair::parse(fields[7])?,
        venue: Venue::BinanceFutures,
        market_type: MarketType::UsdtMarginedPerpetual,
        execution_mode: ExecutionMode::Shadow,
        starting_capital_quote: f64_at(8)?,
        margin_mode: margin_mode(fields[19])?,
        leverage: f64_at(9)?,
        max_notional_quote: f64_at(10)?,
        max_concurrent_positions: narrow(u64_at(18)?)?,
        operation_horizon_secs: u64_at(11)?,
        per_trade_loss_fraction: f64_at(12)?,
        max_exposure_fraction: f64_at(13)?,
        entry_fee_bps: f64_at(14)?,
        exit_fee_bps: f64_at(15)?,
        max_spread_bps: f64_at(16)?,
        minimum_expected_utility_bps: f64_at(17)?,
        kill_switch: kill_switch(fields[20])?,
        subscriptions: subscriptions(fields[28])?,
        book_depth: book_depth(fields[21])?,
        stale_after_ms: u64_at(22)?,
        missing_data_policy: missing_policy(fields[23])?,
        disagreement_policy: disagreement_policy(fields[24])?,
        book_gap_policy: gap_policy(fields[25])?,
        reconnect_limit: narrow(u64_at(26)?)?,
        recovery_backoff_ms: u64_at(27)?,
        futures_evidence_subscriptions: futures_subscriptions(fields[29])?,
        spot_evidence_subscriptions: spot_subscriptions(fields[30])?,
        open_interest_poll_ms: u64_at(31)?,
        futures_freshness_ms: u64_at(32)?,
        spot_freshness_ms: u64_at(33)?,
        open_interest_freshness_ms: u64_at(34)?,
        liquidation_freshness_ms: u64_at(35)?,
        max_cross_source_skew_ms: u64_at(36)?,
        evidence_set_version: fields[37].to_owned(),
        dataset_policy: DatasetPolicy {
            enabled: boolean(fields[38])?,
            queue_capacity: narrow(u64_at(39)?)?,
            segment_rows: narrow(u64_at(40)?)?,
            retention_segments: narrow(u64_at(41)?)?,
        },
    };
    let revision = u64_at(2)?;
    if u64_at(3)? != hash_debug(&legacy) {
        return Err(SettingsError::CorruptRecord);
    }
    let candidate = super::SettingsCandidate {
        pair: legacy.pair,
        venue: legacy.venue,
        market_type: legacy.market_type,
        execution_mode: legacy.execution_mode,
        starting_capital_quote: legacy.starting_capital_quote,
        margin_mode: legacy.margin_mode,
        leverage: legacy.leverage,
        max_notional_quote: legacy.max_notional_quote,
        max_concurrent_positions: legacy.max_concurrent_positions,
        operation_horizon_us: seconds(legacy.operation_horizon_secs)?,
        per_trade_loss_fraction: legacy.per_trade_loss_fraction,
        max_exposure_fraction: legacy.max_exposure_fraction,
        entry_fee_bps: legacy.entry_fee_bps,
        exit_fee_bps: legacy.exit_fee_bps,
        max_spread_bps: legacy.max_spread_bps,
        minimum_expected_utility_bps: legacy.minimum_expected_utility_bps,
        kill_switch: legacy.kill_switch,
        subscriptions: legacy.subscriptions,
        book_depth: legacy.book_depth,
        stale_after_us: millis(legacy.stale_after_ms)?,
        missing_data_policy: legacy.missing_data_policy,
        disagreement_policy: legacy.disagreement_policy,
        book_gap_policy: legacy.book_gap_policy,
        reconnect_limit: legacy.reconnect_limit,
        recovery_backoff_us: millis(legacy.recovery_backoff_ms)?,
        futures_evidence_subscriptions: legacy.futures_evidence_subscriptions,
        spot_evidence_subscriptions: legacy.spot_evidence_subscriptions,
        open_interest_poll_us: millis(legacy.open_interest_poll_ms)?,
        futures_freshness_us: millis(legacy.futures_freshness_ms)?,
        spot_freshness_us: millis(legacy.spot_freshness_ms)?,
        open_interest_freshness_us: millis(legacy.open_interest_freshness_ms)?,
        liquidation_freshness_us: millis(legacy.liquidation_freshness_ms)?,
        max_cross_source_skew_us: millis(legacy.max_cross_source_skew_ms)?,
        evidence_set_version: legacy.evidence_set_version,
        dataset_policy: legacy.dataset_policy,
        observation_policy: super::ObservationPolicy::disabled(),
        book_analysis: super::BookAnalysisPolicy::default(),
        adaptive_model: super::AdaptiveModelPolicy::default(),
    };
    candidate.validate()?;
    Ok(SettingsSnapshot {
        legacy_migration_pending: true,
        revision,
        fingerprint: SettingsSnapshot::hash(&candidate),
        schema_version: SETTINGS_SCHEMA_VERSION,
        author: fields[5].to_owned(),
        reason: LEGACY_MIGRATION_REASON.to_owned(),
        timestamp_us: seconds(u64_at(4)?)?,
        candidate,
    })
}

fn seconds(value: u64) -> Result<u64, SettingsError> {
    seconds_to_micros(value).map_err(|_| SettingsError::CorruptRecord)
}

fn millis(value: u64) -> Result<u64, SettingsError> {
    millis_to_micros(value).map_err(|_| SettingsError::CorruptRecord)
}

fn narrow<T: TryFrom<u64>>(value: u64) -> Result<T, SettingsError> {
    value.try_into().map_err(|_| SettingsError::CorruptRecord)
}

fn boolean(value: &str) -> Result<bool, SettingsError> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn margin_mode(value: &str) -> Result<MarginMode, SettingsError> {
    match value {
        "0" => Ok(MarginMode::Isolated),
        "1" => Ok(MarginMode::Cross),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn kill_switch(value: &str) -> Result<KillSwitch, SettingsError> {
    match value {
        "0" => Ok(KillSwitch::Armed),
        "1" => Ok(KillSwitch::BlockEntries),
        "2" => Ok(KillSwitch::ExitOnly),
        "3" => Ok(KillSwitch::HaltAll),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn book_depth(value: &str) -> Result<BookDepth, SettingsError> {
    match value {
        "1" => Ok(BookDepth::L1),
        "5" => Ok(BookDepth::L5),
        "10" => Ok(BookDepth::L10),
        "20" => Ok(BookDepth::L20),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn missing_policy(value: &str) -> Result<MissingDataPolicy, SettingsError> {
    match value {
        "0" => Ok(MissingDataPolicy::Degrade),
        "1" => Ok(MissingDataPolicy::Unavailable),
        "2" => Ok(MissingDataPolicy::BlockEntry),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn disagreement_policy(value: &str) -> Result<DisagreementPolicy, SettingsError> {
    match value {
        "0" => Ok(DisagreementPolicy::PreserveConflict),
        "1" => Ok(DisagreementPolicy::ReduceConfidence),
        "2" => Ok(DisagreementPolicy::BlockEntry),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn gap_policy(value: &str) -> Result<BookGapPolicy, SettingsError> {
    match value {
        "0" => Ok(BookGapPolicy::RecoverAndInvalidate),
        "1" => Ok(BookGapPolicy::BlockEntry),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn subscriptions(value: &str) -> Result<Vec<MarketSubscription>, SettingsError> {
    value.split(',').map(base_subscription).collect()
}

fn base_subscription(value: &str) -> Result<MarketSubscription, SettingsError> {
    match value {
        "0" => Ok(MarketSubscription::Trades),
        "1" => Ok(MarketSubscription::Depth),
        "2" => Ok(MarketSubscription::MarkPrice),
        "3" => Ok(MarketSubscription::Funding),
        "4" => Ok(MarketSubscription::OpenInterest),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn futures_subscriptions(value: &str) -> Result<Vec<FuturesEvidenceSubscription>, SettingsError> {
    value.split(',').map(futures_subscription).collect()
}

fn futures_subscription(value: &str) -> Result<FuturesEvidenceSubscription, SettingsError> {
    match value {
        "0" => Ok(FuturesEvidenceSubscription::AggressorTrades),
        "1" => Ok(FuturesEvidenceSubscription::MarkIndexFunding),
        "2" => Ok(FuturesEvidenceSubscription::OpenInterest),
        "3" => Ok(FuturesEvidenceSubscription::Liquidations),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn spot_subscriptions(value: &str) -> Result<Vec<SpotEvidenceSubscription>, SettingsError> {
    value.split(',').map(spot_subscription).collect()
}

fn spot_subscription(value: &str) -> Result<SpotEvidenceSubscription, SettingsError> {
    match value {
        "0" => Ok(SpotEvidenceSubscription::AggressorTrades),
        "1" => Ok(SpotEvidenceSubscription::BookTicker),
        _ => Err(SettingsError::CorruptRecord),
    }
}

#[cfg(test)]
#[path = "legacy_v5_spec.rs"]
mod spec;
