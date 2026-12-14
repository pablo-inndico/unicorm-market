#![cfg(test)]
//! TEST-only parent descriptor and independent bitwise semantic oracle.
use super::*;
use crate::observation_pipeline::{
    family_state::continuation::{FamilyContinuationState, FamilyRow},
    open_interest_owner::continuation::OpenInterestShellState,
    owner::continuation::ParentCaptureHeader,
    reference_owner::continuation::ReferenceShellState,
    rpi_trade::continuation::RpiShellState,
};
use v2_market_observation::*;
use v2_runtime_core::MeasurementUnit;

/// Original ordered context/cursor evidence, never inferred from later state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct FirstRejection {
    pub guard: &'static str,
    pub serial: u64,
    pub deadline: Instant,
    pub checked_at: Instant,
    pub cancellation: Option<(bool, Option<u64>)>,
    pub cursor: Option<RpiContinuationError>,
}
/// TEST-only, one scalar record, default-disabled and explicitly loss-visible.
pub(super) struct RejectionOracle {
    enabled: AtomicBool,
    fault: AtomicBool,
    record: Mutex<Option<FirstRejection>>,
}
impl RejectionOracle {
    pub fn new() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            fault: AtomicBool::new(false),
            record: Mutex::new(None),
        }
    }
    pub fn enable(&self) -> bool {
        self.enabled
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub fn note(&self, record: FirstRejection) {
        if !self.enabled.load(Ordering::Acquire) {
            return;
        }
        let Ok(mut slot) = self.record.try_lock() else {
            self.fault.store(true, Ordering::Release);
            return;
        };
        if slot.is_none() {
            *slot = Some(record);
        }
    }
    pub fn snapshot(&self) -> Result<Option<FirstRejection>, &'static str> {
        if !self.enabled.load(Ordering::Acquire) {
            return Err("rejection oracle unarmed");
        }
        if self.fault.load(Ordering::Acquire) {
            return Err("rejection oracle faulty");
        }
        let Ok(slot) = self.record.try_lock() else {
            self.fault.store(true, Ordering::Release);
            return Err("rejection oracle contended or poisoned");
        };
        let result = *slot;
        drop(slot);
        if self.fault.load(Ordering::Acquire) {
            return Err("rejection oracle faulty");
        }
        Ok(result)
    }
}

#[test]
fn first_rejection_oracle_is_unarmed_by_default_and_retains_only_first_cause() {
    let oracle = RejectionOracle::new();
    let checked_at = Instant::now();
    let first = FirstRejection {
        guard: "deadline",
        serial: 7,
        deadline: checked_at,
        checked_at,
        cancellation: None,
        cursor: None,
    };
    oracle.note(first);
    assert!(oracle.snapshot().is_err());
    assert!(oracle.enable());
    assert!(!oracle.enable());
    assert_eq!(oracle.snapshot(), Ok(None), "disabled note was retained");
    oracle.note(first);
    oracle.note(FirstRejection {
        guard: "generation",
        cancellation: Some((true, Some(9))),
        ..first
    });
    assert_eq!(
        oracle.snapshot(),
        Ok(Some(first)),
        "first original cause was absent or replaced"
    );
}

#[test]
fn first_rejection_oracle_refusal_is_a_sticky_fault() {
    let oracle = RejectionOracle::new();
    assert!(oracle.enable());
    let checked_at = Instant::now();
    let held = oracle.record.lock().unwrap();
    oracle.note(FirstRejection {
        guard: "parent",
        serial: 7,
        deadline: checked_at,
        checked_at,
        cancellation: None,
        cursor: None,
    });
    drop(held);
    assert!(
        oracle.snapshot().is_err(),
        "missed evidence was reported as an empty healthy record"
    );
}

#[test]
fn first_rejection_oracle_snapshot_refusal_and_poison_cannot_report_healthy() {
    for poison in [false, true] {
        let oracle = RejectionOracle::new();
        assert!(oracle.enable());
        if poison {
            let caught = std::panic::catch_unwind(|| {
                let _held = oracle.record.lock().unwrap();
                panic!("controlled diagnostic mutex poison");
            });
            assert!(caught.is_err());
        } else {
            let held = oracle.record.lock().unwrap();
            let result = oracle.snapshot();
            drop(held);
            assert!(result.is_err());
        }
        assert!(
            oracle.snapshot().is_err(),
            "diagnostic refusal/poison was forgotten"
        );
        assert!(
            !oracle.enable(),
            "rearming erased sticky diagnostic history"
        );
    }
}

pub(in crate::observation_pipeline) struct CaptureOracle {
    enabled: AtomicBool,
    recorded: AtomicBool,
    failed: AtomicBool,
    header: Mutex<Option<Box<ParentCaptureHeader>>>,
}
impl CaptureOracle {
    pub fn new() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            recorded: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            header: Mutex::new(None),
        }
    }
    pub fn enable(&self) {
        self.enabled.store(true, Ordering::Release);
    }
    pub fn record(&self, h: &ParentCaptureHeader, expected: &SharedSettingsSnapshot) {
        if !self.enabled.load(Ordering::Acquire) {
            return;
        }
        if self.recorded.swap(true, Ordering::AcqRel)
            || [
                &h.settings,
                &h.reference.settings,
                &h.open_interest.settings,
                &h.open_interest.history_ledger.settings,
                &h.families.settings,
                &h.rpi.settings,
            ]
            .into_iter()
            .any(|s| !Arc::ptr_eq(s, expected))
        {
            self.failed.store(true, Ordering::Release);
            return;
        }
        let Ok(mut slot) = self.header.try_lock() else {
            self.failed.store(true, Ordering::Release);
            return;
        };
        // Exhaustive root decomposition; this is descriptor data, never a cursor.
        let ParentCaptureHeader {
            settings,
            fence,
            admitted_at_us,
            reference,
            open_interest,
            families,
            rpi,
        } = h;
        *slot = Some(Box::new(ParentCaptureHeader {
            settings: settings.clone(),
            fence: *fence,
            admitted_at_us: *admitted_at_us,
            reference: reference.clone(),
            open_interest: open_interest.clone(),
            families: families.clone(),
            rpi: rpi.clone(),
        }));
    }
    pub fn take(&self) -> Result<Option<Box<ParentCaptureHeader>>, &'static str> {
        if self.failed.load(Ordering::Acquire) {
            return Err("invalid parent descriptor oracle");
        }
        self.header
            .try_lock()
            .map(|mut h| h.take())
            .map_err(|_| "parent descriptor oracle contended")
    }
}

trait Exact {
    fn exact(&self, other: &Self) -> bool;
}
fn eq_only<T: Eq>(a: &T, b: &T) -> bool {
    a == b
}
macro_rules! leaves { ($($ty:ty),* $(,)?) => { $(impl Exact for $ty {
    fn exact(&self, other: &Self) -> bool { eq_only(self, other) }
})* }; }
leaves!(
    u8,
    u16,
    u32,
    u64,
    usize,
    bool,
    BaseCaptureRunId,
    PairIdentity,
    SourceIdentity,
    ProviderSampleIdentity,
    LimitationCode,
    LimitationSet,
    MetricId,
    FormulaId,
    MeasurementUnit,
    ObservationAvailability,
    TradeSide,
    VenueId,
    MarketFamily,
    SourceRoute,
    IdentityProvenance,
    HistoricalOpenInterestPeriod,
    BasisContractType,
    ProviderBasisPeriod,
    ProviderBasisRecordKind,
    ObservationFamily,
    SampledSourceState,
    SampledSourceReason,
    HistoricalRecorderState
);
impl Exact for f64 {
    fn exact(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
}
impl Exact for SharedSettingsSnapshot {
    fn exact(&self, other: &Self) -> bool {
        Arc::ptr_eq(self, other)
    }
}
impl<T: Exact> Exact for Option<T> {
    fn exact(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.exact(b),
            (None, None) => true,
            _ => false,
        }
    }
}
impl<T: Exact, const N: usize> Exact for [T; N] {
    fn exact(&self, other: &Self) -> bool {
        self.iter().zip(other).all(|(a, b)| a.exact(b))
    }
}
impl<A: Exact, B: Exact> Exact for (A, B) {
    fn exact(&self, other: &Self) -> bool {
        self.0.exact(&other.0) && self.1.exact(&other.1)
    }
}
impl<T: Exact> Exact for AdmittedReferenceFact<T> {
    fn exact(&self, other: &Self) -> bool {
        let Self { fact, admission } = self;
        fact.exact(&other.fact) && admission.exact(&other.admission)
    }
}
macro_rules! exact_record {
    ($ty:ty { $($field:ident: $ft:ty),* $(,)? }) => {
        impl Exact for $ty {
            fn exact(&self, other:&Self)->bool {
                let Self { $($field),* } = self;
                true $(&& { let value:&$ft=$field; value.exact(&other.$field) })*
            }
        }
    };
}
exact_record!(MetricIdentity {
    metric: MetricId,
    formula: FormulaId,
    unit: MeasurementUnit,
    window_us: u64
});
exact_record!(MetricSnapshot { identity: MetricIdentity, value: Option<f64>, observed_at_us: u64, availability: ObservationAvailability, limitations: LimitationSet });
exact_record!(FamilyCoverage {
    retained_samples: usize,
    complete_samples: usize
});
exact_record!(FamilyRuntimeTelemetry {
    queue_capacity: usize, queue_depth: usize, queue_high_water: usize, loss_boundaries: usize,
    lineage_overflow: u64, coalesced: u64, freshness_us: u64, observed_cadence_us: Option<u64>,
    recoveries: u64, queue_age_us: u64, queue_age_max_us: u64, processing_latency_us: u64,
    processing_latency_max_us: u64, fair_service_turns: u64, recorder_queue_capacity: usize,
    recorder_queue_depth: usize, recorder_queue_high_water: usize, recorder_drops: u64,
    recorder_segments: u64, recorder_records: u64, recorder_available: bool,
});
exact_record!(ReferenceAdmission {
    admission_time_us: u64,
    admission_ordinal: u64,
});
exact_record!(SpotTradePriceFact {
    identity: ProviderSampleIdentity,
    side: TradeSide,
    price: f64,
    quantity: f64,
    limitations: LimitationSet,
});
exact_record!(PerpetualTradePriceFact {
    identity: ProviderSampleIdentity,
    side: TradeSide,
    price: f64,
    quantity: f64,
    limitations: LimitationSet,
});
exact_record!(MarkPriceFact {
    identity: ProviderSampleIdentity,
    price: f64,
});
exact_record!(IndexPriceFact {
    identity: ProviderSampleIdentity,
    price: f64,
});
exact_record!(EstimatedSettlementPriceFact {
    identity: ProviderSampleIdentity,
    price: f64,
});
exact_record!(CurrentFundingFact {
    identity: ProviderSampleIdentity,
    funding_rate: Option<f64>,
    next_funding_time_us: Option<u64>,
});
exact_record!(FundingPolicyAdjustmentSample {
    identity: ProviderSampleIdentity,
    adjusted_rate_cap: f64,
    adjusted_rate_floor: f64,
    funding_interval_hours: u32,
});
exact_record!(ProviderBasisSample {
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
exact_record!(ReferenceSourceQuality {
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
exact_record!(DivergencePolicy {
    stale_after_us: u64,
    max_cross_source_skew_us: u64,
});
exact_record!(PriceDivergenceAssessment {
    metric: MetricSnapshot,
    reference_input: Option<ProviderSampleIdentity>,
    comparison_input: Option<ProviderSampleIdentity>,
});
exact_record!(ProviderBasisPolicy {
    stale_after_us: u64,
    max_cross_source_skew_us: u64,
});
exact_record!(ProviderBasisBoundaryCheckpoint {
    period_end_us: u64,
    spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    basis: PriceDivergenceAssessment,
});
exact_record!(BoundaryCheckpointContinuationState {
    policy: ProviderBasisPolicy,
    latest_spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    latest_perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
    frozen: [Option<ProviderBasisBoundaryCheckpoint>; 3],
    next_boundary_us: Option<u64>,
});
exact_record!(ProviderBasisContinuationState {
    policy: ProviderBasisPolicy,
    retained: [Option<ProviderBasisSample>; 3],
    last_admission: Option<ReferenceAdmission>,
    checkpoints: BoundaryCheckpointContinuationState,
});
exact_record!(ProviderBasisPeriodSnapshot {
    published_at_us: u64,
    retained_periods: usize,
    latest: Option<ProviderBasisSample>,
    retained_checkpoints: usize,
    checkpoints: [Option<ProviderBasisBoundaryCheckpoint>; 3],
    latest_reconciliation: Option<ProviderBasisReconciliationAssessment>,
});
exact_record!(ProviderBasisReconciliationAssessment {
    metric: MetricSnapshot,
    provider_input: Option<ProviderSampleIdentity>,
    spot_input: Option<ProviderSampleIdentity>,
    perpetual_input: Option<ProviderSampleIdentity>,
});
exact_record!(ReferenceContinuationState {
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
exact_record!(ReferenceObservationSnapshot {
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
exact_record!(OpenInterestPolicy {
    freshness_us: u64,
    max_join_skew_us: u64,
    metric_window_us: u64,
});
exact_record!(CurrentOpenInterestView {
    identity: ProviderSampleIdentity,
    open_interest_base: f64,
    requested_cadence_us: u64,
    observed_cadence_us: Option<u64>,
    rate_limited: bool,
    limitations: LimitationSet,
});
exact_record!(CurrentOpenInterestQuality {
    samples: u64,
    drops: u64,
    rate_limits: u64,
    failures: u64,
    last_sample_us: u64,
    observed_cadence_us: Option<u64>,
    backoff_us: u64,
    queue_capacity: usize,
    queue_depth: usize,
    queue_high_water: usize,
    availability: ObservationAvailability,
    limitations: LimitationSet,
});
exact_record!(OpenInterestMetricInputs {
    current: ProviderSampleIdentity,
    previous: Option<ProviderSampleIdentity>,
    mark: Option<ProviderSampleIdentity>,
});
exact_record!(HistoricalOpenInterestDatasetStatus {
    enabled: bool,
    source_generation: u64,
    received_rows: u64,
    persisted_rows: u64,
    lost_rows: u64,
    late_rows: u64,
    requests: u64,
    rate_limits: u64,
    source_dropped_rows: u64,
    source_queue_depth: usize,
    source_queue_high_water: usize,
    backoff_us: u64,
    last_receive_time_us: u64,
    age_us: u64,
    observed_cadence_us: Option<u64>,
    duplicate_rows: u64,
    changed_tuple_rows: u64,
    temporal_regression_rows: u64,
    settings_mismatch_rows: u64,
    recorder_state: HistoricalRecorderState,
    source_availability: ObservationAvailability,
    source_limitations: LimitationSet,
    availability: ObservationAvailability,
    limitations: LimitationSet,
});
exact_record!(OpenInterestObservationSnapshot {
    schema_version: u32,
    current: Option<CurrentOpenInterestView>,
    current_quality: CurrentOpenInterestQuality,
    relative_change: MetricSnapshot,
    relative_inputs: Option<OpenInterestMetricInputs>,
    marked_quote_amount: MetricSnapshot,
    marked_inputs: Option<OpenInterestMetricInputs>,
    history: HistoricalOpenInterestDatasetStatus,
});
exact_record!(OpenInterestContinuationState {
    schema_version: u32,
    settings_revision: u64,
    settings_fingerprint: u64,
    policy: OpenInterestPolicy,
    current: Option<CurrentOpenInterestView>,
    selected_mark: Option<(ProviderSampleIdentity, f64)>,
    snapshot: OpenInterestObservationSnapshot,
});
exact_record!(RpiContinuationHeader {
    schema_version: u32, settings_revision: u64, settings_fingerprint: u64, pair: PairIdentity,
    window_us: u64, capacity: usize, retained_samples: usize, total_quantity: f64, rpi_quantity: f64,
    missing_non_rpi: usize, covered_non_rpi: usize, last_sequence: Option<u64>,
    last_receive_time_us: u64, capacity_loss_until_us: u64, overflow_until_us: u64,
    total_words: [u64;34], rpi_words: [u64;34], arithmetic_gaps: usize, arithmetic_invalid: bool,
});
exact_record!(RpiShellState {
    schema_version: u32, settings: v2_runtime_core::SharedSettingsSnapshot,
    domain: Option<RpiContinuationHeader>, latest: Option<[MetricSnapshot;2]>,
    coverage: Option<FamilyCoverage>, generation: u64,
});
exact_record!(ReferenceShellState {
    schema_version: u32, settings: v2_runtime_core::SharedSettingsSnapshot,
    domain: ReferenceContinuationState, stale_after_us: u64, max_cross_source_skew_us: u64,
    next_admission_ordinal: u64, latest: Option<ReferenceObservationSnapshot>,
});
exact_record!(FamilyRow {
    family: ObservationFamily, last_source: Option<SourceIdentity>, coverage: Option<FamilyCoverage>,
    generation: u64, last_sequence: u64, observed: u64, lost: u64, last_receive_time_us: u64,
    availability: ObservationAvailability, limitations_len: usize,
    limitations: [Option<LimitationCode>;64], telemetry: FamilyRuntimeTelemetry,
});
exact_record!(FamilyContinuationState {
    schema_version: u32,
    settings: v2_runtime_core::SharedSettingsSnapshot,
    rows: [FamilyRow; 12],
});

// The ledger's private type contains raw u64 tuple bits plus complete Settings.
// Whole-value equality covers all fields; Eq-bound rows cannot hide f64 values.
impl Exact for OpenInterestShellState {
    fn exact(&self, other: &Self) -> bool {
        let Self {
            schema_version,
            settings,
            domain,
            policy,
            history,
            enabled,
            assessed_at_us,
            history_ledger,
            audit_accounted,
        } = self;
        schema_version.exact(&other.schema_version)
            && settings.exact(&other.settings)
            && domain.exact(&other.domain)
            && policy.exact(&other.policy)
            && history.exact(&other.history)
            && enabled.exact(&other.enabled)
            && assessed_at_us.exact(&other.assessed_at_us)
            && audit_accounted.exact(&other.audit_accounted)
            && history_ledger.schema_version == other.history_ledger.schema_version
            && Arc::ptr_eq(&history_ledger.settings, &other.history_ledger.settings)
            && eq_only(&history_ledger.capture, &other.history_ledger.capture)
            && history_ledger.retained_len == other.history_ledger.retained_len
            && eq_only(&history_ledger.retained, &other.history_ledger.retained)
            && history_ledger.greatest_period_end_us == other.history_ledger.greatest_period_end_us
    }
}

#[test]
fn nested_scalar_oracle_distinguishes_signed_zero_and_optional_presence() {
    assert!(
        !Some(-0.0f64).exact(&Some(0.0)),
        "optional scalar oracle normalized signed zero"
    );
    assert!(!Some(0.0f64).exact(&None));
    let mut candidate = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 1;
    let settings = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .unwrap();
    let owner = crate::observation_pipeline::rpi_trade::RpiTradeState::new(&settings);
    let a = crate::observation_pipeline::rpi_trade::continuation::RpiShellCapture::try_from((
        &owner, &settings, 100,
    ))
    .unwrap()
    .state;
    let mut b = a.clone();
    b.domain.as_mut().unwrap().total_quantity = -0.0;
    assert_eq!(a, b);
    assert!(
        !a.exact(&b),
        "complete role oracle normalized a nested scalar"
    );
}

pub(super) fn quantity(sequence: u64) -> f64 {
    ((sequence % 8) + 1) as f64 * 0.125
}
pub(super) fn verify_row(bytes: &[u8], sequence: u64, time_base: u64) -> Result<(), String> {
    if bytes.len() != 32 {
        return Err("wrong row width".into());
    }
    let read = |at| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    let total = quantity(sequence);
    let missing = sequence % 7 == 0;
    let expected_rpi = if missing { 0 } else { (total * 0.25).to_bits() };
    let expected_flags = if missing { 2 } else { 1 };
    if read(0)
        != time_base
            .checked_add(sequence)
            .ok_or("receive time overflow")?
        || read(8) != total.to_bits()
        || read(16) != expected_rpi
        || bytes[24] != expected_flags
        || bytes[25..].iter().any(|byte| *byte != 0)
    {
        return Err(format!(
            "original row {sequence} differs from independently specified input bits"
        ));
    }
    Ok(())
}

/// Independent streaming semantics; framing integrity is checked separately.
pub(super) fn verify_file(
    path: &std::path::Path,
    scope: &v2_market_dataset::continuation::CandidateScope,
    h: &ParentCaptureHeader,
    time_base: u64,
) -> Result<(), String> {
    use crate::observation_pipeline::shell_state::codec::DecodeRequest;
    use std::io::Read;
    use v2_market_observation::continuation::{ContinuationInstanceId, ProcessingFence};
    let checked = v2_market_dataset::continuation::inspect_candidate_framing(
        path,
        h.settings.clone(),
        scope,
    )?;
    if checked.rpi_rows != 262_144 || checked.frame_count != 519 {
        return Err("wrong maximum framing counts".into());
    }
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut prefix = [0; 70];
    file.read_exact(&mut prefix).map_err(|e| e.to_string())?;
    let u64_at = |at| u64::from_le_bytes(prefix[at..at + 8].try_into().unwrap());
    let instance =
        ContinuationInstanceId::new(u64_at(16), u64_at(24)).map_err(|e| format!("{e:?}"))?;
    let fence = ProcessingFence::new(instance, u64_at(32));
    let count = u16::from_le_bytes(prefix[68..70].try_into().unwrap()) as usize;
    if count > 128
        || count != scope.capture.as_str().len()
        || &prefix[..8] != b"V2CONT01"
        || u32::from_le_bytes(prefix[8..12].try_into().unwrap()) != 1
        || u32::from_le_bytes(prefix[12..16].try_into().unwrap()) != h.settings.schema_version()
        || fence != h.fence
        || fence != scope.fence
        || u64_at(40) != h.admitted_at_us
        || u64_at(40) != scope.admitted_at_us
        || u64_at(48) != h.settings.revision()
        || u64_at(56) != h.settings.fingerprint()
        || u32::from_le_bytes(prefix[64..68].try_into().unwrap()) != 262_144
    {
        return Err("File prefix is not the actual parent oracle scope".into());
    }
    let mut id = [0; 128];
    file.read_exact(&mut id[..count])
        .map_err(|e| e.to_string())?;
    if &id[..count] != scope.capture.as_str().as_bytes() {
        return Err("wrong actual base capture".into());
    }
    let mut buffer = [0u8; 16_384];
    let (mut states, mut rows, mut row_frames) = (0u16, 0u64, 0usize);
    loop {
        file.read_exact(&mut buffer[..4])
            .map_err(|e| e.to_string())?;
        let length = (u32::from_le_bytes(buffer[..4].try_into().unwrap()) as usize)
            .checked_add(4)
            .ok_or("frame overflow")?;
        if !(54..=buffer.len()).contains(&length) {
            return Err("frame exceeds bounded reader".into());
        }
        file.read_exact(&mut buffer[4..length])
            .map_err(|e| e.to_string())?;
        let kind = u16::from_le_bytes(buffer[12..14].try_into().unwrap());
        let payload = &buffer[22..length - 32];
        let request = DecodeRequest {
            bytes: payload,
            settings: &h.settings,
            cut: h.admitted_at_us,
        };
        match kind {
            1..=4 if kind == states + 1 && rows == 0 => {
                let same = match kind {
                    1 => OpenInterestShellState::try_from(request)
                        .map_err(|e| e.to_string())?
                        .exact(&h.open_interest),
                    2 => ReferenceShellState::try_from(request)
                        .map_err(|e| e.to_string())?
                        .exact(&h.reference),
                    3 => FamilyContinuationState::try_from(request)
                        .map_err(|e| e.to_string())?
                        .exact(&h.families),
                    _ => RpiShellState::try_from(request)
                        .map_err(|e| e.to_string())?
                        .exact(&h.rpi),
                };
                if !same {
                    return Err(format!(
                        "complete role {kind} differs in value, bits, presence or Settings allocation"
                    ));
                }
                states += 1;
            }
            5 if states == 4 && !payload.is_empty() && payload.len() % 32 == 0 => {
                row_frames += 1;
                for row in payload.chunks_exact(32) {
                    rows = rows.checked_add(1).ok_or("row count overflow")?;
                    if rows > 262_144 {
                        return Err("later inputs leaked into original row range".into());
                    }
                    verify_row(row, rows, time_base)?;
                }
            }
            6 if states == 4 && rows == 262_144 && row_frames == 515 => break,
            _ => return Err("missing, extra or misplaced complete state/row frame".into()),
        }
    }
    let mut tail = [0];
    if file.read(&mut tail).map_err(|e| e.to_string())? != 0 {
        return Err("trailing candidate bytes".into());
    }
    Ok(())
}

#[test]
fn row_oracle_rejects_scalar_presence_reserved_and_range_changes() {
    let mut row = [0u8; 32];
    row[..8].copy_from_slice(&1002u64.to_le_bytes());
    row[8..16].copy_from_slice(&0.375f64.to_bits().to_le_bytes());
    row[16..24].copy_from_slice(&0.09375f64.to_bits().to_le_bytes());
    row[24] = 1;
    assert!(verify_row(&row, 2, 1000).is_ok());
    for offset in [0, 8, 16, 24, 31] {
        let mut changed = row;
        changed[offset] ^= 1;
        assert!(
            verify_row(&changed, 2, 1000).is_err(),
            "ignored field byte {offset}"
        );
    }
    assert!(verify_row(&row, 3, 1000).is_err());
    assert!(verify_row(&row[..31], 2, 1000).is_err());
}

#[test]
fn parent_oracle_is_disabled_by_default_once_only_and_fails_closed_on_contention() {
    crate::observation_pipeline::owner::continuation::control_spec::with_owner(
        "native-oracle-control",
        |fixture| {
            let capture = fixture.capture();
            let h = capture.as_ref();
            let oracle = CaptureOracle::new();
            oracle.record(h, fixture.settings());
            assert!(oracle.take().unwrap().is_none());
            oracle.enable();
            oracle.record(h, fixture.settings());
            let recorded = oracle.take().unwrap().unwrap();
            assert!(recorded.rpi.exact(&h.rpi));
            assert!(recorded.reference.exact(&h.reference));
            assert!(recorded.open_interest.exact(&h.open_interest));
            assert!(recorded.families.exact(&h.families));
            oracle.record(h, fixture.settings());
            assert!(
                oracle.take().is_err(),
                "duplicate evidence was silently overwritten"
            );
            let contended = CaptureOracle::new();
            contended.enable();
            let held = contended.header.lock().unwrap();
            contended.record(h, fixture.settings());
            drop(held);
            assert!(contended.take().is_err());
            let mismatch = CaptureOracle::new();
            mismatch.enable();
            let equal = Arc::new((**fixture.settings()).clone());
            mismatch.record(h, &equal);
            assert!(
                mismatch.take().is_err(),
                "equivalent copied Settings authenticated the oracle"
            );
        },
    );
}
