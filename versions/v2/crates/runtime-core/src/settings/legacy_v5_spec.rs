use super::*;
use crate::{FailureCode, SettingsPort, SettingsRepository};
use std::sync::Mutex;

struct MigrationRepository {
    serialized: Mutex<String>,
    saves: Mutex<usize>,
}

impl SettingsRepository for MigrationRepository {
    fn load_latest(&self) -> Result<Option<SettingsSnapshot>, FailureCode> {
        SettingsSnapshot::deserialize(&self.serialized.lock().expect("serialized"))
            .map(Some)
            .map_err(|error| error.failure_code())
    }

    fn save(&self, snapshot: &SettingsSnapshot) -> Result<(), FailureCode> {
        *self.serialized.lock().expect("serialized") = snapshot.serialize();
        *self.saves.lock().expect("saves") += 1;
        Ok(())
    }
}

fn candidate() -> SettingsCandidate {
    SettingsCandidate {
        pair: CurrencyPair::parse("BTCUSDT").expect("pair"),
        venue: Venue::BinanceFutures,
        market_type: MarketType::UsdtMarginedPerpetual,
        execution_mode: ExecutionMode::Shadow,
        starting_capital_quote: 10_000.0,
        margin_mode: MarginMode::Isolated,
        leverage: 1.0,
        max_notional_quote: 10_000.0,
        max_concurrent_positions: 1,
        operation_horizon_secs: 600,
        per_trade_loss_fraction: 0.01,
        max_exposure_fraction: 0.25,
        entry_fee_bps: 5.0,
        exit_fee_bps: 5.0,
        max_spread_bps: 10.0,
        minimum_expected_utility_bps: 0.0,
        kill_switch: KillSwitch::Armed,
        subscriptions: vec![MarketSubscription::Trades, MarketSubscription::Depth],
        book_depth: BookDepth::L5,
        stale_after_ms: 3_000,
        missing_data_policy: MissingDataPolicy::Unavailable,
        disagreement_policy: DisagreementPolicy::PreserveConflict,
        book_gap_policy: BookGapPolicy::RecoverAndInvalidate,
        reconnect_limit: 8,
        recovery_backoff_ms: 250,
        futures_evidence_subscriptions: vec![
            FuturesEvidenceSubscription::AggressorTrades,
            FuturesEvidenceSubscription::MarkIndexFunding,
            FuturesEvidenceSubscription::OpenInterest,
            FuturesEvidenceSubscription::Liquidations,
        ],
        spot_evidence_subscriptions: vec![
            SpotEvidenceSubscription::AggressorTrades,
            SpotEvidenceSubscription::BookTicker,
        ],
        open_interest_poll_ms: 5_000,
        futures_freshness_ms: 3_000,
        spot_freshness_ms: 3_000,
        open_interest_freshness_ms: 15_000,
        liquidation_freshness_ms: 5_000,
        max_cross_source_skew_ms: 1_000,
        evidence_set_version: "institutional-public-v1".to_owned(),
        dataset_policy: DatasetPolicy {
            enabled: true,
            queue_capacity: 4_096,
            segment_rows: 10_000,
            retention_segments: 64,
        },
    }
}

fn record(candidate: &SettingsCandidate, fingerprint: u64) -> String {
    let subscriptions = candidate
        .subscriptions
        .iter()
        .map(|value| (*value as u8).to_string())
        .collect::<Vec<_>>()
        .join(",");
    let futures = candidate
        .futures_evidence_subscriptions
        .iter()
        .map(|value| (*value as u8).to_string())
        .collect::<Vec<_>>()
        .join(",");
    let spot = candidate
        .spot_evidence_subscriptions
        .iter()
        .map(|value| (*value as u8).to_string())
        .collect::<Vec<_>>()
        .join(",");
    [
        "V2".to_owned(),
        "5".to_owned(),
        "7".to_owned(),
        fingerprint.to_string(),
        "1700000000".to_owned(),
        "operator".to_owned(),
        "update".to_owned(),
        candidate.pair.as_str().to_owned(),
        candidate.starting_capital_quote.to_string(),
        candidate.leverage.to_string(),
        candidate.max_notional_quote.to_string(),
        candidate.operation_horizon_secs.to_string(),
        candidate.per_trade_loss_fraction.to_string(),
        candidate.max_exposure_fraction.to_string(),
        candidate.entry_fee_bps.to_string(),
        candidate.exit_fee_bps.to_string(),
        candidate.max_spread_bps.to_string(),
        candidate.minimum_expected_utility_bps.to_string(),
        candidate.max_concurrent_positions.to_string(),
        (candidate.margin_mode as u8).to_string(),
        (candidate.kill_switch as u8).to_string(),
        (candidate.book_depth as u8).to_string(),
        candidate.stale_after_ms.to_string(),
        (candidate.missing_data_policy as u8).to_string(),
        (candidate.disagreement_policy as u8).to_string(),
        (candidate.book_gap_policy as u8).to_string(),
        candidate.reconnect_limit.to_string(),
        candidate.recovery_backoff_ms.to_string(),
        subscriptions,
        futures,
        spot,
        candidate.open_interest_poll_ms.to_string(),
        candidate.futures_freshness_ms.to_string(),
        candidate.spot_freshness_ms.to_string(),
        candidate.open_interest_freshness_ms.to_string(),
        candidate.liquidation_freshness_ms.to_string(),
        candidate.max_cross_source_skew_ms.to_string(),
        candidate.evidence_set_version.clone(),
        u8::from(candidate.dataset_policy.enabled).to_string(),
        candidate.dataset_policy.queue_capacity.to_string(),
        candidate.dataset_policy.segment_rows.to_string(),
        candidate.dataset_policy.retention_segments.to_string(),
    ]
    .join("|")
}

#[test]
fn valid_v5_record_migrates_once_to_canonical_microseconds() {
    let legacy = candidate();
    let encoded = record(&legacy, hash_debug(&legacy));
    let fields = encoded.split('|').collect::<Vec<_>>();
    let snapshot = deserialize(&fields).expect("migrated settings");

    assert_eq!(snapshot.schema_version(), SETTINGS_SCHEMA_VERSION);
    assert_eq!(snapshot.revision(), 7);
    assert_eq!(snapshot.candidate().operation_horizon_us, 600_000_000);
    assert_eq!(snapshot.candidate().stale_after_us, 3_000_000);
    assert_eq!(snapshot.candidate().recovery_backoff_us, 250_000);
    assert_eq!(snapshot.candidate().open_interest_poll_us, 5_000_000);
    assert_ne!(snapshot.fingerprint(), hash_debug(&legacy));
}

#[test]
fn v5_migration_rejects_bad_identity_and_conversion_overflow() {
    let legacy = candidate();
    let bad_identity = record(&legacy, hash_debug(&legacy).wrapping_add(1));
    let fields = bad_identity.split('|').collect::<Vec<_>>();
    assert_eq!(deserialize(&fields), Err(SettingsError::CorruptRecord));

    let mut overflowing = candidate();
    overflowing.operation_horizon_secs = u64::MAX;
    let encoded = record(&overflowing, hash_debug(&overflowing));
    let fields = encoded.split('|').collect::<Vec<_>>();
    assert_eq!(deserialize(&fields), Err(SettingsError::CorruptRecord));
}

#[test]
fn restore_rewrites_a_supported_v5_record_as_canonical_v6_once() {
    let legacy = candidate();
    let repository = MigrationRepository {
        serialized: Mutex::new(record(&legacy, hash_debug(&legacy))),
        saves: Mutex::new(0),
    };
    let settings = SettingsPort::new();

    let restored = settings
        .restore(&repository)
        .expect("restore migration")
        .expect("snapshot");
    assert_eq!(restored.schema_version(), SETTINGS_SCHEMA_VERSION);
    assert!(
        repository
            .serialized
            .lock()
            .expect("serialized")
            .starts_with("V2|6|")
    );
    assert_eq!(*repository.saves.lock().expect("saves"), 1);

    SettingsPort::new()
        .restore(&repository)
        .expect("restore canonical record");
    assert_eq!(*repository.saves.lock().expect("saves"), 1);
}
