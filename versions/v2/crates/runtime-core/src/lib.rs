//! V2 framework-agnostic runtime contracts and bounded orchestration.

mod book_freshness;
mod canonical_book;
mod canonical_book_support;
mod context;
mod context_features;
mod context_replay;
mod contracts;
mod coordinator;
mod envelope;
mod event;
mod event_time;
mod event_time_merge;
mod evidence_contract;
mod evidence_cross;
mod evidence_derivatives;
mod evidence_derivatives_forced;
mod evidence_flow;
mod evidence_liquidity;
mod evidence_liquidity_change;
mod evidence_quality;
mod evidence_resources;
mod evidence_stage;
mod evidence_stage_support;
mod evidence_wire;
mod exact_grid;
mod horizon;
mod market;
mod market_identity;
pub use market_identity::MarketSourceState;
pub use {
    book_freshness::book_validity_at,
    event_time_merge::{EventTimeMerge, MergeConfigError, MergedEvent},
};
mod market_observation;
mod market_views;
mod market_visual;
mod measurement;
mod operator;
mod operator_policy;
mod operator_policy_codec;
mod operator_sources;
mod operator_sources_codec;
mod operator_top_account_policy;
mod operator_top_account_policy_codec;
mod operator_wire;
mod operator_wire_encode;
mod operator_wire_market;
mod operator_wire_values;
mod persistence;
mod queue;
mod replay;
mod rolling_loss;
mod runtime_clock;
mod session_runtime;
mod session_runtime_event;
mod settings;
pub use settings::{AdaptiveModelPolicy, BookAnalysisPolicy};
mod settings_view;
mod telemetry;

pub use canonical_book::{CANONICAL_BOOK_LEVELS, CANONICAL_BOOK_POLICY_VERSION};
pub use context::{
    ContextAggregator, ContextFeatures, ContextSnapshot, HorizonCoverage, measure_horizon_coverage,
};
pub use contracts::{
    AssessmentEnvelopeV2, ExecutionPort, MarketInputPort, OperatorSnapshotPort, PersistencePort,
    PublicationPort, ReplayPort, RiskPort, SettingsRepository, ShadowPort,
};
pub use coordinator::{
    Coordinator, CoordinatorConfig, CoordinatorSnapshot, IngressOutcome, SnapshotPublisher,
};
pub use envelope::{AssessmentEnvelope, Authority, DecisionClass, FailureCode, Stage, StageHealth};
pub use event::NormalizedEvent;
pub use evidence_contract::{
    AggressorSide, AggressorTradeEvent, EvidenceAuthority, EvidenceFamily, EvidenceFamilySnapshot,
    EvidenceLifecycle, EvidenceMetric, EvidenceReplayPolicy, EvidenceSnapshot, LiquidationEvent,
    OpenInterestSample, ReferencePriceEvent, SourceIdentity, SourceVenue, SpotBookEvent,
    SpotTradeEvent,
};
pub use evidence_cross::CrossMarketCalculator;
pub use evidence_derivatives::DerivativesPressureCalculator;
pub use evidence_flow::ExecutedFlowCalculator;
pub use evidence_liquidity::LiquidityDynamicsCalculator;
pub use evidence_quality::{
    EVIDENCE_QUALITY_SCHEMA_VERSION, EvidenceAuthorityAssessment, EvidenceAuthorityPolicy,
    EvidenceQuality,
};
pub use evidence_resources::{EvidenceReplayEnvelope, EvidenceResourcePolicy};
pub use evidence_stage::MarketEvidenceStage;
pub use exact_grid::{
    ExactBookLevel, GridError, INSTRUMENT_GRID_SCHEMA_VERSION, InstrumentGrid, PriceTicks,
    QuantityLots,
};
pub use horizon::{
    BarrierAuthority, CONTEXT_POLICY_VERSION, ContextWindowPolicy, CostReconciliation,
    OperationProfile, TimeoutPolicy,
};
pub use market::{
    BookApplyOutcome, BookDepth, BookLevel, BookValidity, DepthDelta, DepthSnapshot,
    LocalOrderBook, MarkPriceEvent, MarketApplyOutcome, MarketDistanceView, MarketEvent,
    MarketRankView, MarketRuntime, MarketStateSnapshot, MarketSubscription, TradeEvent,
};
pub use market_observation::{MarketObservationKind, MarketObservationSnapshot};
pub use market_views::MARKET_VIEW_SCHEMA_VERSION;
pub use market_visual::{
    MARKET_VISUAL_SCHEMA_VERSION, MarketPricePoint, MarketVisualLevel, MarketVisualProjector,
    MarketVisualSnapshot,
};
pub use measurement::{
    BaseQuantity, BasisPoints, DurationMicros, Fraction, INTERNAL_MEASUREMENT_SCHEMA_VERSION,
    LeverageMultiple, MICROS_PER_MILLISECOND, MICROS_PER_SECOND, MeasurementError, MeasurementUnit,
    PriceQuotePerBase, QuoteAmount, QuoteAmountPerSecond, Ratio, UnixMicros, bps_to_fraction,
    bps_to_percent, coverage_bps, fraction_to_bps, micros_to_millis_floor, micros_to_seconds,
    micros_to_seconds_floor, millis_to_micros, quote_amount_per_second, quote_notional,
    ratio_to_bps, ratio_to_percent, relative_change_bps, seconds_to_micros, spread_bps,
    validate_finite, validate_fraction, validate_non_negative, validate_positive, validate_ratio,
};
pub use operator::{OperatorCommand, OperatorPort, OperatorSnapshot};
pub use operator_policy::{
    GlobalAccountPolicyEdit, GlobalAccountPolicyView, GlobalAccountRuntimePolicy,
};
pub use operator_policy_codec::{
    GLOBAL_ACCOUNT_POLICY_WIRE_MAX_BYTES, decode_global_account_policy,
    decode_global_account_policy_edit, encode_global_account_policy,
    encode_global_account_policy_edit,
};
pub use operator_sources::{ObservationControlsView, ObservationSwitch};
pub use operator_sources_codec::{
    OBSERVATION_CONTROLS_WIRE_MAX_BYTES, decode_observation_controls, decode_observation_switch,
    encode_observation_controls, encode_observation_switch,
};
pub use operator_wire::decode_operator_snapshot;
pub use operator_wire_encode::encode_operator_snapshot;
pub use persistence::FileSettingsRepository;
pub use queue::{BoundedQueue, QueueOutcome, QueueSnapshot, QueueStatus};
pub use replay::{ReplayInput, ReplayOutput, replay};
pub use session_runtime::{SessionRuntime, SupervisionSnapshot};
pub use settings::{
    BookGapPolicy, CurrencyPair, DEFAULT_MARKET_STALE_AFTER_US, DatasetPolicy, DisagreementPolicy,
    ExecutionMode, FuturesEvidenceSubscription, KillSwitch, MarginMode, MarketType,
    MissingDataPolicy, ObservationPolicy, SessionState, SettingsCandidate, SettingsError,
    SettingsPort, SettingsSnapshot, SharedSettingsSnapshot, SpotEvidenceSubscription, Venue,
};
pub use settings_view::{SettingsViewModel, SettingsViewState};
pub use telemetry::{LatencyDistribution, LatencyReadiness, LatencySummary, LatencyWindow};

#[cfg(test)]
#[path = "runtime_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "evidence_spec.rs"]
mod evidence_spec;

#[cfg(test)]
#[path = "measurement_spec.rs"]
mod measurement_spec;

#[cfg(test)]
#[path = "settings_compat_spec.rs"]
mod settings_compat_spec;

pub use operator_top_account_policy::{
    TopAccountPolicyEdit, TopAccountPolicyView, TopAccountRuntimePolicy,
};
pub use operator_top_account_policy_codec::{
    TOP_ACCOUNT_POLICY_WIRE_MAX_BYTES, decode_top_account_policy, decode_top_account_policy_edit,
    encode_top_account_policy, encode_top_account_policy_edit,
};

mod operator_top_position_policy;
mod operator_top_position_policy_codec;
pub use operator_top_position_policy::{
    TopPositionPolicyEdit, TopPositionPolicyView, TopPositionRuntimePolicy,
};
pub use operator_top_position_policy_codec::{
    TOP_POSITION_POLICY_WIRE_MAX_BYTES, decode_top_position_policy,
    decode_top_position_policy_edit, encode_top_position_policy, encode_top_position_policy_edit,
};
