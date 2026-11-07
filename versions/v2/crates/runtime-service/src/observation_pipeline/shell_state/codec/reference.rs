//! Every retained Reference field, including independent frozen/pending state.
use super::*;
use v2_market_observation::*;

impl<T: Wire> Wire for AdmittedReferenceFact<T> {
    const MAX_BYTES: usize = T::MAX_BYTES + ReferenceAdmission::MAX_BYTES;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        let Self { fact, admission } = self;
        fact.put(out)?;
        admission.put(out)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        Ok(Self {
            fact: T::get(input)?,
            admission: ReferenceAdmission::get(input)?,
        })
    }
}

record!(ReferenceAdmission {
    admission_time_us: u64,
    admission_ordinal: u64,
});

record!(SpotTradePriceFact {
    identity: ProviderSampleIdentity,
    side: TradeSide,
    price: f64,
    quantity: f64,
    limitations: LimitationSet,
});

record!(PerpetualTradePriceFact {
    identity: ProviderSampleIdentity,
    side: TradeSide,
    price: f64,
    quantity: f64,
    limitations: LimitationSet,
});

record!(MarkPriceFact {
    identity: ProviderSampleIdentity,
    price: f64,
});

record!(IndexPriceFact {
    identity: ProviderSampleIdentity,
    price: f64,
});

record!(EstimatedSettlementPriceFact {
    identity: ProviderSampleIdentity,
    price: f64,
});

record!(CurrentFundingFact {
    identity: ProviderSampleIdentity,
    funding_rate: Option<f64>,
    next_funding_time_us: Option<u64>,
});

record!(FundingPolicyAdjustmentSample {
    identity: ProviderSampleIdentity,
    adjusted_rate_cap: f64,
    adjusted_rate_floor: f64,
    funding_interval_hours: u32,
});

record!(ProviderBasisSample {
    identity: ProviderSampleIdentity,
    contract_type: BasisContractType,
    period: ProviderBasisPeriod,
    period_start_us: u64,
    index_price: f64,
    futures_price: f64,
    absolute_basis: f64,
    basis_rate: f64,
    annualized_basis_rate: Option<f64>,
    admission: ReferenceAdmission,
    provider_period_revision: Option<u64>,
    record_kind: ProviderBasisRecordKind,
    is_new_value: bool,
    closed_at_confirmation: bool,
    limitations: LimitationSet,
});

record!(ReferenceSourceQuality {
    family: ObservationFamily,
    identity: ProviderSampleIdentity,
    state: SampledSourceState,
    reason: SampledSourceReason,
    requests: u64,
    provider_weight: u64,
    rate_limits: u64,
    queue_depth: usize,
    queue_high_water: usize,
    dropped_outputs: u64,
    backoff_us: u64,
    limitations: LimitationSet,
});

record!(DivergencePolicy {
    stale_after_us: u64,
    max_cross_source_skew_us: u64,
});

record!(PriceDivergenceAssessment {
    metric: MetricSnapshot,
    reference_input: Option<ProviderSampleIdentity>,
    comparison_input: Option<ProviderSampleIdentity>,
});

record!(ProviderBasisPolicy {
    stale_after_us: u64,
    max_cross_source_skew_us: u64,
});

record!(ProviderBasisBoundaryCheckpoint {
    period_end_us: u64,
    spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    basis: PriceDivergenceAssessment,
});

record!(BoundaryCheckpointContinuationState {
    policy: ProviderBasisPolicy,
    latest_spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    latest_perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    frozen: [Option<ProviderBasisBoundaryCheckpoint>; 3],
    next_boundary_us: Option<u64>,
});

record!(ProviderBasisContinuationState {
    policy: ProviderBasisPolicy,
    retained: [Option<ProviderBasisSample>; 3],
    last_admission: Option<ReferenceAdmission>,
    checkpoints: BoundaryCheckpointContinuationState,
});

record!(ProviderBasisPeriodSnapshot {
    published_at_us: u64,
    retained_periods: usize,
    latest: Option<ProviderBasisSample>,
    retained_checkpoints: usize,
    checkpoints: [Option<ProviderBasisBoundaryCheckpoint>; 3],
    latest_reconciliation: Option<ProviderBasisReconciliationAssessment>,
});

record!(ProviderBasisReconciliationAssessment {
    metric: MetricSnapshot,
    provider_input: Option<ProviderSampleIdentity>,
    spot_input: Option<ProviderSampleIdentity>,
    perpetual_input: Option<ProviderSampleIdentity>,
});

record!(ReferenceContinuationState {
    schema_version: u32,
    settings_revision: u64,
    settings_fingerprint: u64,
    pair: PairIdentity,
    divergence_policy: DivergencePolicy,
    periods: ProviderBasisContinuationState,
    last_admission: Option<ReferenceAdmission>,
    spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    mark: Option<AdmittedReferenceFact<MarkPriceFact>>,
    index: Option<AdmittedReferenceFact<IndexPriceFact>>,
    settlement: Option<AdmittedReferenceFact<EstimatedSettlementPriceFact>>,
    funding: Option<AdmittedReferenceFact<CurrentFundingFact>>,
    funding_policy: Option<AdmittedReferenceFact<FundingPolicyAdjustmentSample>>,
    funding_policy_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
    provider_basis_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
});

record!(ReferenceObservationSnapshot {
    schema_version: u16,
    settings_revision: u64,
    settings_fingerprint: u64,
    published_at_us: u64,
    latest_admission: Option<ReferenceAdmission>,
    spot_trade: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    perpetual_trade: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    mark: Option<AdmittedReferenceFact<MarkPriceFact>>,
    index: Option<AdmittedReferenceFact<IndexPriceFact>>,
    estimated_settlement: Option<AdmittedReferenceFact<EstimatedSettlementPriceFact>>,
    current_funding: Option<AdmittedReferenceFact<CurrentFundingFact>>,
    funding_policy: Option<AdmittedReferenceFact<FundingPolicyAdjustmentSample>>,
    funding_policy_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
    provider_basis_quality: Option<AdmittedReferenceFact<ReferenceSourceQuality>>,
    spot_perpetual_basis: PriceDivergenceAssessment,
    mark_index_premium: PriceDivergenceAssessment,
    periods: ProviderBasisPeriodSnapshot,
});
