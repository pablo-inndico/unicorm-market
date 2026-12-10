use crate::{
    BasisPoints, BookDepth, ContextWindowPolicy, DurationMicros, FailureCode, Fraction,
    LeverageMultiple, MarketSubscription, OperationProfile, QuoteAmount, SettingsRepository,
    UnixMicros,
};
use std::sync::{Arc, Mutex};

mod adaptive_model;
pub use adaptive_model::AdaptiveModelPolicy;
mod book_analysis;
mod codec;
pub use book_analysis::BookAnalysisPolicy;
#[cfg(test)]
mod book_analysis_spec;
pub(crate) mod fingerprint;
mod footprint;
mod legacy_v5;
mod positioning;
#[cfg(test)]
#[path = "settings/positioning_fixtures.rs"]
mod positioning_fixtures;
mod support;
use support::{
    DEFAULT_FUNDING_POLICY_POLL_US, DEFAULT_FUNDING_POLICY_STALE_AFTER_US,
    DEFAULT_OPEN_INTEREST_POLL_US, DEFAULT_OPERATION_HORIZON_US, DEFAULT_PROVIDER_BASIS_POLL_US,
    DEFAULT_PROVIDER_BASIS_STALE_AFTER_US, DEFAULT_RECOVERY_BACKOFF_US, DEFAULT_STALE_AFTER_US,
    MIN_OPEN_INTEREST_POLL_US, MIN_OPERATION_HORIZON_US, SETTINGS_SCHEMA_VERSION,
    SETTINGS_SCHEMA_VERSION_V7, SETTINGS_SCHEMA_VERSION_V8, futures_subscriptions, now_us,
    spot_subscriptions,
};

/// Safe pre-Apply stale threshold used while no accepted Settings snapshot exists.
pub const DEFAULT_MARKET_STALE_AFTER_US: DurationMicros = DEFAULT_STALE_AFTER_US;
const LEGACY_MIGRATION_REASON: &str = "migrated from settings schema v5";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrencyPair(String);
impl CurrencyPair {
    pub fn parse(value: &str) -> Result<Self, SettingsError> {
        let normalized = value.trim().to_ascii_uppercase();
        if normalized.len() < 7
            || !normalized.ends_with("USDT")
            || !normalized[..normalized.len() - 4]
                .chars()
                .all(|c| c.is_ascii_alphabetic())
        {
            return Err(SettingsError::InvalidPair);
        }
        Ok(Self(normalized))
    }
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Venue {
    BinanceFutures,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarketType {
    UsdtMarginedPerpetual,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionMode {
    Shadow,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarginMode {
    Isolated,
    Cross,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KillSwitch {
    Armed,
    BlockEntries,
    ExitOnly,
    HaltAll,
}

/// Economically distinct Binance Futures evidence channels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FuturesEvidenceSubscription {
    AggressorTrades,
    MarkIndexFunding,
    OpenInterest,
    Liquidations,
}

/// Minimum Binance Spot reference channels used for point-in-time alignment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpotEvidenceSubscription {
    AggressorTrades,
    BookTicker,
}

/// Bounded research-dataset policy. This is not the decision audit ledger.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DatasetPolicy {
    pub enabled: bool,
    pub queue_capacity: usize,
    pub segment_rows: usize,
    pub retention_segments: usize,
}

/// Additive observation-source policy shared in the complete Settings snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservationPolicy {
    pub executed_trade_bridge: bool,
    pub rpi_depth_source: bool,
    pub reference_price_bridge: bool,
    pub forced_liquidation_bridge: bool,
    pub current_open_interest_bridge: bool,
    pub historical_open_interest_sampler: bool,
    pub global_account_ratio_sampler: bool,
    pub top_trader_account_ratio_sampler: bool,
    pub top_trader_position_ratio_sampler: bool,
    pub companion_recording_enabled: bool,
    pub operator_appendix_enabled: bool,
    pub high_rate_queue_capacity: usize,
    pub depth_queue_capacity: usize,
    pub reference_queue_capacity: usize,
    pub liquidation_queue_capacity: usize,
    pub sampled_queue_capacity: usize,
    pub loss_lineage_capacity: usize,
    pub max_operator_appendix_bytes: usize,
    pub funding_policy_sampler_enabled: bool,
    pub provider_basis_sampler_enabled: bool,
    pub funding_policy_poll_us: DurationMicros,
    pub funding_policy_stale_after_us: DurationMicros,
    pub provider_basis_poll_us: DurationMicros,
    pub provider_basis_stale_after_us: DurationMicros,
    /// Canonical sampling cadence for the global-account aggregate.
    pub global_account_ratio_poll_us: DurationMicros,
    /// Canonical provider-age budget; at least poll plus the fixed period.
    pub global_account_ratio_stale_after_us: DurationMicros,
    /// Canonical sampling cadence for the top-trader account population.
    pub top_trader_account_ratio_poll_us: DurationMicros,
    /// Canonical provider-age budget for the top-trader account population.
    pub top_trader_account_ratio_stale_after_us: DurationMicros,
    /// Canonical sampling cadence for the top-trader position population.
    pub top_trader_position_ratio_poll_us: DurationMicros,
    /// Canonical provider-age budget for the top-trader position population.
    pub top_trader_position_ratio_stale_after_us: DurationMicros,
}

impl ObservationPolicy {
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            executed_trade_bridge: false,
            rpi_depth_source: false,
            reference_price_bridge: false,
            forced_liquidation_bridge: false,
            current_open_interest_bridge: false,
            historical_open_interest_sampler: false,
            global_account_ratio_sampler: false,
            top_trader_account_ratio_sampler: false,
            top_trader_position_ratio_sampler: false,
            companion_recording_enabled: false,
            operator_appendix_enabled: false,
            high_rate_queue_capacity: 8_192,
            depth_queue_capacity: 512,
            reference_queue_capacity: 128,
            liquidation_queue_capacity: 128,
            sampled_queue_capacity: 32,
            loss_lineage_capacity: 64,
            max_operator_appendix_bytes: 65_536,
            funding_policy_sampler_enabled: false,
            provider_basis_sampler_enabled: false,
            funding_policy_poll_us: DEFAULT_FUNDING_POLICY_POLL_US,
            funding_policy_stale_after_us: DEFAULT_FUNDING_POLICY_STALE_AFTER_US,
            provider_basis_poll_us: DEFAULT_PROVIDER_BASIS_POLL_US,
            provider_basis_stale_after_us: DEFAULT_PROVIDER_BASIS_STALE_AFTER_US,
            global_account_ratio_poll_us: positioning::DEFAULT_POLL_US,
            global_account_ratio_stale_after_us: positioning::DEFAULT_STALE_US,
            top_trader_account_ratio_poll_us: positioning::DEFAULT_POLL_US,
            top_trader_account_ratio_stale_after_us: positioning::DEFAULT_STALE_US,
            top_trader_position_ratio_poll_us: positioning::DEFAULT_POLL_US,
            top_trader_position_ratio_stale_after_us: positioning::DEFAULT_STALE_US,
        }
    }

    #[must_use]
    pub fn is_disabled_default(&self) -> bool {
        self == &Self::disabled()
    }

    #[must_use]
    pub fn slice_c_policy_is_default(&self) -> bool {
        !self.funding_policy_sampler_enabled
            && !self.provider_basis_sampler_enabled
            && self.funding_policy_poll_us == DEFAULT_FUNDING_POLICY_POLL_US
            && self.funding_policy_stale_after_us == DEFAULT_FUNDING_POLICY_STALE_AFTER_US
            && self.provider_basis_poll_us == DEFAULT_PROVIDER_BASIS_POLL_US
            && self.provider_basis_stale_after_us == DEFAULT_PROVIDER_BASIS_STALE_AFTER_US
    }

    fn validate(&self) -> bool {
        self.high_rate_queue_capacity > 0
            && self.depth_queue_capacity > 0
            && self.reference_queue_capacity > 0
            && self.liquidation_queue_capacity > 0
            && self.sampled_queue_capacity > 0
            && self.loss_lineage_capacity > 0
            && self.max_operator_appendix_bytes > 0
            && self.max_operator_appendix_bytes
                <= crate::operator_wire::MAX_OBSERVATION_APPENDIX_BYTES
            && self.funding_policy_poll_us > 0
            && self.funding_policy_stale_after_us >= self.funding_policy_poll_us
            && self.provider_basis_poll_us > 0
            && self.provider_basis_stale_after_us >= self.provider_basis_poll_us
            && self.positioning_is_valid()
    }
}

impl Default for ObservationPolicy {
    fn default() -> Self {
        Self::disabled()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsCandidate {
    pair: CurrencyPair,
    pub venue: Venue,
    pub market_type: MarketType,
    pub execution_mode: ExecutionMode,
    pub starting_capital_quote: QuoteAmount,
    pub margin_mode: MarginMode,
    pub leverage: LeverageMultiple,
    pub max_notional_quote: QuoteAmount,
    pub max_concurrent_positions: u32,
    /// The only operator-selected temporal authority. Context windows and
    /// lifecycle values are derived by `ContextWindowPolicy`.
    pub operation_horizon_us: DurationMicros,
    pub per_trade_loss_fraction: Fraction,
    pub max_exposure_fraction: Fraction,
    pub entry_fee_bps: BasisPoints,
    pub exit_fee_bps: BasisPoints,
    pub max_spread_bps: BasisPoints,
    pub minimum_expected_utility_bps: BasisPoints,
    pub kill_switch: KillSwitch,
    pub subscriptions: Vec<MarketSubscription>,
    /// Operator/TUI view depth only. Capture, canonical retention, and analysis
    /// continue from the deepest source-backed book independently.
    pub book_depth: BookDepth,
    pub stale_after_us: DurationMicros,
    pub missing_data_policy: MissingDataPolicy,
    pub disagreement_policy: DisagreementPolicy,
    pub book_gap_policy: BookGapPolicy,
    pub reconnect_limit: u32,
    pub recovery_backoff_us: DurationMicros,
    pub futures_evidence_subscriptions: Vec<FuturesEvidenceSubscription>,
    pub spot_evidence_subscriptions: Vec<SpotEvidenceSubscription>,
    pub open_interest_poll_us: DurationMicros,
    pub futures_freshness_us: DurationMicros,
    pub spot_freshness_us: DurationMicros,
    pub open_interest_freshness_us: DurationMicros,
    pub liquidation_freshness_us: DurationMicros,
    pub max_cross_source_skew_us: DurationMicros,
    pub evidence_set_version: String,
    pub dataset_policy: DatasetPolicy,
    pub observation_policy: ObservationPolicy,
    pub book_analysis: BookAnalysisPolicy,
    pub adaptive_model: AdaptiveModelPolicy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MissingDataPolicy {
    Degrade,
    Unavailable,
    BlockEntry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DisagreementPolicy {
    PreserveConflict,
    ReduceConfidence,
    BlockEntry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookGapPolicy {
    RecoverAndInvalidate,
    BlockEntry,
}

impl SettingsCandidate {
    pub fn minimal(pair: &str) -> Self {
        Self {
            pair: CurrencyPair::parse(pair).expect("test pair"),
            venue: Venue::BinanceFutures,
            market_type: MarketType::UsdtMarginedPerpetual,
            execution_mode: ExecutionMode::Shadow,
            starting_capital_quote: 10_000.0,
            margin_mode: MarginMode::Isolated,
            leverage: 1.0,
            max_notional_quote: 10_000.0,
            max_concurrent_positions: 1,
            operation_horizon_us: DEFAULT_OPERATION_HORIZON_US,
            per_trade_loss_fraction: 0.01,
            max_exposure_fraction: 0.25,
            entry_fee_bps: 5.0,
            exit_fee_bps: 5.0,
            max_spread_bps: 10.0,
            minimum_expected_utility_bps: 0.0,
            kill_switch: KillSwitch::Armed,
            subscriptions: vec![MarketSubscription::Trades, MarketSubscription::Depth],
            book_depth: BookDepth::L5,
            stale_after_us: DEFAULT_STALE_AFTER_US,
            missing_data_policy: MissingDataPolicy::Unavailable,
            disagreement_policy: DisagreementPolicy::PreserveConflict,
            book_gap_policy: BookGapPolicy::RecoverAndInvalidate,
            reconnect_limit: 8,
            recovery_backoff_us: DEFAULT_RECOVERY_BACKOFF_US,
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
            open_interest_poll_us: DEFAULT_OPEN_INTEREST_POLL_US,
            futures_freshness_us: 3_000_000,
            spot_freshness_us: 3_000_000,
            open_interest_freshness_us: 15_000_000,
            liquidation_freshness_us: 5_000_000,
            max_cross_source_skew_us: 1_000_000,
            evidence_set_version: "institutional-public-v1".to_owned(),
            dataset_policy: DatasetPolicy {
                enabled: true,
                queue_capacity: 4_096,
                segment_rows: 10_000,
                retention_segments: 64,
            },
            observation_policy: ObservationPolicy::disabled(),
            book_analysis: BookAnalysisPolicy::default(),
            adaptive_model: AdaptiveModelPolicy::default(),
        }
    }
    #[must_use]
    pub fn pair(&self) -> &CurrencyPair {
        &self.pair
    }
    pub fn set_pair(&mut self, pair: &str) -> Result<(), SettingsError> {
        self.pair = CurrencyPair::parse(pair)?;
        Ok(())
    }
    #[must_use]
    pub fn operation_profile(&self) -> OperationProfile {
        let policy = ContextWindowPolicy::from_operation_horizon(self.operation_horizon_us);
        OperationProfile::from_policy(
            policy,
            self.entry_fee_bps,
            self.exit_fee_bps,
            self.max_spread_bps,
        )
    }
    pub fn validate(&self) -> Result<(), SettingsError> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        if !positive(self.starting_capital_quote)
            || !positive(self.max_notional_quote)
            || !positive(self.leverage)
            || self.leverage > 125.0
            || self.max_concurrent_positions == 0
            || self.operation_horizon_us < MIN_OPERATION_HORIZON_US
            || !(0.0..=1.0).contains(&self.per_trade_loss_fraction)
            || !(0.0..=1.0).contains(&self.max_exposure_fraction)
            || !self.entry_fee_bps.is_finite()
            || self.entry_fee_bps < 0.0
            || !self.exit_fee_bps.is_finite()
            || self.exit_fee_bps < 0.0
            || !self.max_spread_bps.is_finite()
            || self.max_spread_bps < 0.0
            || !self.minimum_expected_utility_bps.is_finite()
            || self.subscriptions.is_empty()
            || self.stale_after_us == 0
            || self.reconnect_limit == 0
            || self.recovery_backoff_us == 0
            || self.futures_evidence_subscriptions.is_empty()
            || self.spot_evidence_subscriptions.is_empty()
            || self.open_interest_poll_us < MIN_OPEN_INTEREST_POLL_US
            || self.futures_freshness_us == 0
            || self.spot_freshness_us == 0
            || self.open_interest_freshness_us < self.open_interest_poll_us
            || self.liquidation_freshness_us == 0
            || self.max_cross_source_skew_us == 0
            || self.evidence_set_version.trim().is_empty()
            || self.dataset_policy.queue_capacity == 0
            || self.dataset_policy.segment_rows == 0
            || self.dataset_policy.retention_segments == 0
            || !self.observation_policy.validate()
            || !self.adaptive_model.valid()
            || self.adaptive_model.enabled
                && self.adaptive_model.retention_us <= self.operation_horizon_us
            || !self
                .book_analysis
                .valid(self.operation_profile().policy.fast_window_us)
        {
            return Err(SettingsError::InvalidValues);
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsSnapshot {
    // Decode-only provenance, never serialized or inferred from reason text.
    legacy_migration_pending: bool,
    revision: u64,
    fingerprint: u64,
    schema_version: u32,
    author: String,
    reason: String,
    timestamp_us: UnixMicros,
    candidate: SettingsCandidate,
}

/// One immutable applied settings revision shared by internal runtime modules.
/// Cloning this handle never clones or reduces the underlying candidate.
pub type SharedSettingsSnapshot = Arc<SettingsSnapshot>;

impl SettingsSnapshot {
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }
    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }
    #[must_use]
    pub fn pair(&self) -> &CurrencyPair {
        self.candidate.pair()
    }
    #[must_use]
    pub fn candidate(&self) -> &SettingsCandidate {
        &self.candidate
    }
    #[must_use]
    pub fn operation_profile(&self) -> OperationProfile {
        self.candidate.operation_profile()
    }
    #[must_use]
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }
    fn hash(candidate: &SettingsCandidate) -> u64 {
        Self::hash_for_schema(candidate, Self::schema_version_for(candidate))
            .expect("Apply selects a supported Settings schema")
    }

    fn schema_version_for(candidate: &SettingsCandidate) -> u32 {
        if candidate.adaptive_model != AdaptiveModelPolicy::default() {
            adaptive_model::SCHEMA_VERSION
        } else if candidate.book_analysis != BookAnalysisPolicy::default() {
            book_analysis::SCHEMA_VERSION
        } else if candidate.observation_policy.positioning_requires_v9() {
            positioning::SCHEMA_VERSION
        } else if !candidate.observation_policy.slice_c_policy_is_default() {
            SETTINGS_SCHEMA_VERSION_V8
        } else if candidate.observation_policy.is_disabled_default() {
            SETTINGS_SCHEMA_VERSION
        } else {
            SETTINGS_SCHEMA_VERSION_V7
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionState {
    Closed,
    Open,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SettingsError {
    SessionOpen,
    InvalidPair,
    InvalidValues,
    NoSnapshot,
    Persistence(FailureCode),
    CorruptRecord,
    UnsupportedSchema,
    StaleRevision,
}
impl SettingsError {
    #[must_use]
    pub fn failure_code(&self) -> FailureCode {
        match self {
            Self::CorruptRecord => FailureCode::CorruptRecord,
            Self::UnsupportedSchema => FailureCode::UnsupportedSchema,
            Self::Persistence(c) => *c,
            _ => FailureCode::InvalidConfiguration,
        }
    }
}

#[derive(Clone)]
pub struct SettingsPort {
    state: Arc<Mutex<SettingsState>>,
}
struct SettingsState {
    snapshot: Option<SharedSettingsSnapshot>,
    state: SessionState,
    loaded: Option<SharedSettingsSnapshot>,
}
impl Default for SettingsState {
    fn default() -> Self {
        Self {
            snapshot: None,
            state: SessionState::Closed,
            loaded: None,
        }
    }
}
impl SettingsPort {
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(SettingsState::default())),
        }
    }
    pub fn apply(
        &self,
        candidate: SettingsCandidate,
    ) -> Result<SharedSettingsSnapshot, SettingsError> {
        self.apply_with_metadata(candidate, "operator", "update")
    }
    pub fn apply_if_revision(
        &self,
        expected_revision: u64,
        candidate: SettingsCandidate,
    ) -> Result<SharedSettingsSnapshot, SettingsError> {
        let current = self
            .state
            .lock()
            .expect("settings lock")
            .snapshot
            .as_ref()
            .map_or(0, |v| v.revision);
        if current != expected_revision {
            return Err(SettingsError::StaleRevision);
        }
        self.apply(candidate)
    }
    pub fn apply_with_metadata(
        &self,
        candidate: SettingsCandidate,
        author: &str,
        reason: &str,
    ) -> Result<SharedSettingsSnapshot, SettingsError> {
        let mut s = self.state.lock().expect("settings lock");
        if s.state == SessionState::Open {
            return Err(SettingsError::SessionOpen);
        }
        candidate.validate()?;
        if let Some(existing) = s.snapshot.as_ref() {
            if existing.candidate == candidate
                && existing.schema_version == SettingsSnapshot::schema_version_for(&candidate)
            {
                return Ok(existing.clone());
            }
        }
        let revision = s.snapshot.as_ref().map_or(1, |v| v.revision + 1);
        let snapshot = Arc::new(SettingsSnapshot {
            legacy_migration_pending: false,
            revision,
            fingerprint: SettingsSnapshot::hash(&candidate),
            schema_version: SettingsSnapshot::schema_version_for(&candidate),
            author: author.to_owned(),
            reason: reason.to_owned(),
            timestamp_us: now_us(),
            candidate,
        });
        s.snapshot = Some(Arc::clone(&snapshot));
        Ok(snapshot)
    }
    pub fn apply_persisted(
        &self,
        candidate: SettingsCandidate,
        repository: &dyn SettingsRepository,
    ) -> Result<SharedSettingsSnapshot, SettingsError> {
        let snapshot = self.preview(candidate)?;
        if let Some(existing) = self.accepted_snapshot() {
            if existing.candidate == snapshot.candidate
                && existing.schema_version == snapshot.schema_version
            {
                return Ok(existing);
            }
        }
        repository
            .save(snapshot.as_ref())
            .map_err(SettingsError::Persistence)?;
        self.state.lock().expect("settings lock").snapshot = Some(Arc::clone(&snapshot));
        Ok(snapshot)
    }
    fn preview(
        &self,
        candidate: SettingsCandidate,
    ) -> Result<SharedSettingsSnapshot, SettingsError> {
        candidate.validate()?;
        let s = self.state.lock().expect("settings lock");
        if s.state == SessionState::Open {
            return Err(SettingsError::SessionOpen);
        }
        let revision = s.snapshot.as_ref().map_or(1, |v| v.revision + 1);
        Ok(Arc::new(SettingsSnapshot {
            legacy_migration_pending: false,
            revision,
            fingerprint: SettingsSnapshot::hash(&candidate),
            schema_version: SettingsSnapshot::schema_version_for(&candidate),
            author: "operator".to_owned(),
            reason: "update".to_owned(),
            timestamp_us: now_us(),
            candidate,
        }))
    }
    pub fn restore(
        &self,
        repository: &dyn SettingsRepository,
    ) -> Result<Option<SharedSettingsSnapshot>, SettingsError> {
        let mut snapshot = repository
            .load_latest()
            .map_err(SettingsError::Persistence)?;
        if let Some(migrated) = snapshot
            .as_mut()
            .filter(|value| value.legacy_migration_pending)
        {
            migrated.legacy_migration_pending = false;
            repository
                .save(migrated)
                .map_err(SettingsError::Persistence)?;
        }
        let snapshot = snapshot.map(Arc::new);
        self.state.lock().expect("settings lock").snapshot = snapshot.clone();
        Ok(snapshot)
    }
    pub fn open_session(&self) -> Result<SharedSettingsSnapshot, SettingsError> {
        let mut s = self.state.lock().expect("settings lock");
        let snapshot = s.snapshot.clone().ok_or(SettingsError::NoSnapshot)?;
        s.state = SessionState::Open;
        s.loaded = Some(Arc::clone(&snapshot));
        Ok(snapshot)
    }
    pub fn close_session(&self) -> Result<(), SettingsError> {
        let mut s = self.state.lock().expect("settings lock");
        s.state = SessionState::Closed;
        s.loaded = None;
        Ok(())
    }
    #[must_use]
    pub fn state(&self) -> SessionState {
        self.state.lock().expect("settings lock").state
    }
    #[must_use]
    pub fn loaded_snapshot(&self) -> Option<SharedSettingsSnapshot> {
        self.state.lock().expect("settings lock").loaded.clone()
    }
    #[must_use]
    pub fn accepted_snapshot(&self) -> Option<SharedSettingsSnapshot> {
        self.state.lock().expect("settings lock").snapshot.clone()
    }

    /// Returns the single snapshot authorized for runtime consumers.
    /// An open session is pinned to its loaded snapshot; while closed, the
    /// latest accepted snapshot is the safe-boundary authority.
    #[must_use]
    pub fn runtime_snapshot(&self) -> Option<SharedSettingsSnapshot> {
        let state = self.state.lock().expect("settings lock");
        match state.state {
            SessionState::Open => state.loaded.clone(),
            SessionState::Closed => state.snapshot.clone(),
        }
    }
}

impl Default for SettingsPort {
    fn default() -> Self {
        Self::new()
    }
}
