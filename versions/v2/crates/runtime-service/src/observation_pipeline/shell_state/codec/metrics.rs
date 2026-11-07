use super::*;
use v2_market_observation::*;
use v2_runtime_core::MeasurementUnit;
// Raw field codecs add no global timestamp/freshness restriction. The role's
// existing validator owns scheduled-future and independent-cache semantics.
record!(MetricIdentity {
    metric: MetricId,
    formula: FormulaId,
    unit: MeasurementUnit,
    window_us: u64
});
record!(MetricSnapshot { identity: MetricIdentity, value: Option<f64>, observed_at_us: u64, availability: ObservationAvailability, limitations: LimitationSet });
record!(FamilyCoverage {
    retained_samples: usize,
    complete_samples: usize
});
record!(FamilyRuntimeTelemetry {
    queue_capacity: usize, queue_depth: usize, queue_high_water: usize, loss_boundaries: usize,
    lineage_overflow: u64, coalesced: u64, freshness_us: u64, observed_cadence_us: Option<u64>,
    recoveries: u64, queue_age_us: u64, queue_age_max_us: u64, processing_latency_us: u64,
    processing_latency_max_us: u64, fair_service_turns: u64, recorder_queue_capacity: usize,
    recorder_queue_depth: usize, recorder_queue_high_water: usize, recorder_drops: u64,
    recorder_segments: u64, recorder_records: u64, recorder_available: bool,
});
