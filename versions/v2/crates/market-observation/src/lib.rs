//! Pure typed observations and bounded deterministic reducers for Roadmap 5E.

/// Additive processing-fence and permanent-history accounting vocabulary.
pub mod continuation;

mod identity;
pub mod liquidation;
#[cfg(test)]
mod liquidation_spec;
mod metric;
mod observation;
mod open_interest;
mod point_currency;
pub mod positioning;
mod public_trade;
mod reducer;
mod reference;
mod rpi_depth;
mod rpi_executed;
mod snapshot;
mod transport_quality;
pub use public_trade::{
    MAX_PUBLIC_TRADE_INPUTS, ProviderTradeFact, PublicTradeInput, PublicTradeQuality,
    PublicTradeSnapshot, TradeFactError, TradeQuantityUnit,
};
pub use transport_quality::{MarketTransportSnapshot, TransportEpochSnapshot, TransportKnowledge};
mod source_quality;

/// Version of the observation contract vocabulary.
pub const OBSERVATION_SCHEMA_VERSION: u32 = 1;

pub use identity::{
    DataClass, IdentityError, IdentityProvenance, LimitationCode, LimitationSet, MarketFamily,
    ObservationFamily, PairIdentity, ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
};
pub use metric::{FormulaId, MetricId, MetricIdentity, MetricScalar, MetricValue};
pub use observation::{
    Observation, ObservationHeader, ObservationPayload, TradeSide, TypedObservation,
};
pub use open_interest::{
    CurrentOpenInterestQuality, CurrentOpenInterestView, HistoricalOpenInterestDatasetStatus,
    HistoricalOpenInterestPeriod, HistoricalRecorderState, OPEN_INTEREST_STATE_SCHEMA_VERSION,
    OpenInterestApplyOutcome, OpenInterestContinuationState, OpenInterestLatencyQuality,
    OpenInterestMetricInputs, OpenInterestObservationSnapshot, OpenInterestPolicy,
    OpenInterestReducer, OpenInterestSourceQuality, OpenInterestStateError,
    ProviderReportedValueUnit,
};
pub use point_currency::{
    POINT_CURRENCY_SCHEMA_VERSION, PointCurrencyQualitySnapshot, PointCurrencyState,
    PointInputProvenance, PointInputQuality, PointProducerKind, PointTimeBasis,
};
pub use reducer::{BoundedReducer, BoundedSequenceWindow, Sequenced};
pub use reference::{
    AdmittedReferenceFact, BasisContractType, BoundaryCheckpointContinuationState,
    CurrentFundingFact, DivergencePolicy, EstimatedSettlementPriceFact,
    FundingPolicyAdjustmentSample, IndexPriceFact, MarkIndexPremiumReducer, MarkPriceFact,
    PerpetualTradePriceFact, PriceDivergenceAssessment, ProviderBasisBoundaryCheckpoint,
    ProviderBasisCandidate, ProviderBasisContinuationState, ProviderBasisPeriod,
    ProviderBasisPeriodError, ProviderBasisPeriodReducer, ProviderBasisPeriodSnapshot,
    ProviderBasisPolicy, ProviderBasisReconciliationAssessment, ProviderBasisRecordKind,
    ProviderBasisSample, REFERENCE_OBSERVATION_SNAPSHOT_SCHEMA_VERSION, ReferenceAdmission,
    ReferenceContinuationError, ReferenceContinuationState, ReferenceFact, ReferenceFactBatch,
    ReferenceObservationReducer, ReferenceObservationSnapshot, ReferenceStateError,
    SpotPerpetualBasisReducer, SpotTradePriceFact,
};
pub use rpi_depth::{
    RpiDepthApplyOutcome, RpiDepthAvailability, RpiDepthBook, RpiDepthBookError,
    RpiDepthBookSnapshot, RpiDepthDelta, RpiDepthGridEndpoint, RpiDepthGridFilter,
    RpiDepthGridProvenance, RpiDepthLossCause, RpiDepthLossLineage, RpiDepthObservation,
    RpiDepthQualitySnapshot, RpiDepthSnapshot,
};
pub use rpi_executed::continuation::{
    RpiContinuationCursor, RpiContinuationError, RpiContinuationHeader, RpiContinuationRow,
    RpiRestoreBuilder,
};
pub use rpi_executed::{
    RpiExecutedReducer, RpiExecutedSnapshot, RpiExecutedTrade, RpiReducerOutcome,
};
pub use snapshot::{
    FamilyCoverage, FamilyRuntimeTelemetry, FamilySnapshot, MetricSnapshot,
    ObservationAvailability, ObservationSnapshot,
};
pub use source_quality::{ReferenceSourceQuality, SampledSourceReason, SampledSourceState};
pub use v2_runtime_core::{MeasurementError, MeasurementUnit as CanonicalUnit};

#[cfg(test)]
#[path = "open_interest_spec.rs"]
mod open_interest_spec;
#[cfg(test)]
#[path = "reference_period_spec.rs"]
mod reference_period_spec;
#[cfg(test)]
#[path = "reference_spec.rs"]
mod reference_spec;
#[cfg(test)]
#[path = "reference_state_spec.rs"]
mod reference_state_spec;
#[cfg(test)]
#[path = "rpi_depth_spec.rs"]
mod rpi_depth_spec;
#[cfg(test)]
#[path = "observation_spec.rs"]
mod spec;

#[cfg(test)]
mod continuation_spec;
#[cfg(test)]
mod rpi_continuation_characterization_spec;
#[cfg(test)]
#[path = "rpi_continuation_model_spec.rs"]
mod rpi_continuation_model_spec;

/// Immutable F2 source/change/ingress/access publication contract.
pub use snapshot::{TopTraderAccountPublication, TopTraderPositionPublication};

mod publication_qualification;
pub use publication_qualification::{
    OpenInterestPublicationQualification, PUBLICATION_QUALIFICATION_SCHEMA,
    PublicationQualificationSnapshot, ReferencePublicationQualification,
    RpiPublicationQualification, TradePublicationQualification, suppress_point,
};
