use std::fmt::Debug;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{
    CONTEXT_POLICY_VERSION, DurationMicros, FuturesEvidenceSubscription, SpotEvidenceSubscription,
    UnixMicros,
};

pub(super) const SETTINGS_SCHEMA_VERSION: u32 = 6;
pub(super) const SETTINGS_SCHEMA_VERSION_V7: u32 = 7;
pub(super) const SETTINGS_SCHEMA_VERSION_V8: u32 = 8;
pub(super) const DEFAULT_OPERATION_HORIZON_US: DurationMicros = 600_000_000;
pub(super) const MIN_OPERATION_HORIZON_US: DurationMicros = 1_000_000;
pub(super) const DEFAULT_STALE_AFTER_US: DurationMicros = 3_000_000;
pub(super) const DEFAULT_RECOVERY_BACKOFF_US: DurationMicros = 250_000;
pub(super) const DEFAULT_OPEN_INTEREST_POLL_US: DurationMicros = 5_000_000;
pub(super) const MIN_OPEN_INTEREST_POLL_US: DurationMicros = 1_000_000;
pub(super) const DEFAULT_FUNDING_POLICY_POLL_US: DurationMicros = 300_000_000;
pub(super) const DEFAULT_FUNDING_POLICY_STALE_AFTER_US: DurationMicros = 900_000_000;
pub(super) const DEFAULT_PROVIDER_BASIS_POLL_US: DurationMicros = 60_000_000;
pub(super) const DEFAULT_PROVIDER_BASIS_STALE_AFTER_US: DurationMicros = 600_000_000;

pub(super) fn hash_debug(value: &impl Debug) -> u64 {
    format!("{CONTEXT_POLICY_VERSION}|{value:?}")
        .bytes()
        .fold(1469598103934665603, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(1099511628211)
        })
}

pub(super) fn now_us() -> UnixMicros {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock must follow Unix epoch")
        .as_micros()
        .try_into()
        .expect("Unix timestamp must fit canonical microseconds")
}

pub(super) fn futures_subscriptions(
    value: &str,
) -> Result<Vec<FuturesEvidenceSubscription>, super::SettingsError> {
    value
        .split(',')
        .map(|value| match value {
            "0" => Ok(FuturesEvidenceSubscription::AggressorTrades),
            "1" => Ok(FuturesEvidenceSubscription::MarkIndexFunding),
            "2" => Ok(FuturesEvidenceSubscription::OpenInterest),
            "3" => Ok(FuturesEvidenceSubscription::Liquidations),
            _ => Err(super::SettingsError::CorruptRecord),
        })
        .collect()
}

pub(super) fn spot_subscriptions(
    value: &str,
) -> Result<Vec<SpotEvidenceSubscription>, super::SettingsError> {
    value
        .split(',')
        .map(|value| match value {
            "0" => Ok(SpotEvidenceSubscription::AggressorTrades),
            "1" => Ok(SpotEvidenceSubscription::BookTicker),
            _ => Err(super::SettingsError::CorruptRecord),
        })
        .collect()
}
