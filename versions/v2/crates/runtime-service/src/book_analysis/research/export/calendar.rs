//! Optional report projection. Domain inference and selected counts are reused.
use super::*;
use std::collections::BTreeMap;
use v2_market_analysis::LiveProcedureReport;

pub(super) fn diagnostics(s: &LiveProcedureStudy, r: &LiveProcedureReport) -> Value {
    let Some(support) = r.calendar_support else {
        return Value::Null;
    };
    let strata: Vec<_> = support.iter().enumerate().map(|(k, p)| {
        let start = s.protocol().test_blocks()[k].start_us;
        let end = start + p.prefix_slots as u64 * s.protocol().origin_stride_us();
        let mut capture = BTreeMap::new();
        let mut labels = BTreeMap::new();
        let mut forecast = BTreeMap::new();
        let mut inputs: [BTreeMap<String, usize>; 6] = std::array::from_fn(|_| BTreeMap::new());
        for a in s.slot_audit().iter().filter(|a| (start..end).contains(&a.scheduled_us)) {
            bump(&mut capture, a.reason);
        }
        for o in s.origins().iter().filter(|o| o.slot.block == Some(k) && o.slot.slot_in_block < p.prefix_slots) {
            if o.forecast.is_none() { bump(&mut forecast, o.reason); }
            let Some(i) = o.record else { continue; };
            let row = &r.fixed.records()[i];
            for (map, reason) in inputs.iter_mut().zip(row.input_reasons) { bump(map, reason); }
            match r.fixed.timeline().rows()[row.timeline_index].state {
                EvaluationLabelState::Excluded(reason) => { *labels.entry(format!("{reason:?}")).or_insert(0) += 1; }
                EvaluationLabelState::Pending => { *labels.entry("Pending".to_owned()).or_insert(0) += 1; }
                EvaluationLabelState::Matured(_) => {}
            }
        }
        json!({"selected":p.selected,"scheduled_slots":p.scheduled_slots,"selected_prefix_slots":p.prefix_slots,
            "unselected_prefix_slots":p.prefix_slots-p.selected,"post_quota_unused_slots":p.post_quota_slots,
            "selected_span_us":p.selected_span_us,"longest_unselected_gap_slots":p.longest_unselected_gap,
            "occupied_disjoint_l20_cells":p.occupied_l20_cells,"observed_epoch_changes":p.observed_epoch_changes,
            "capture_unavailability_by_reason":capture,"label_exclusions_by_reason":labels,
            "forecast_unavailability_by_reason":forecast,"input_unavailability_by_field":inputs})
    }).collect();
    let bands = r.calendar_inference.as_ref().map(|c| c.bands.map(|b| json!({
        "bandwidth_slots":b.length,"improvement_ci_bps":[b.improvement.lower_bps,b.improvement.upper_bps],
        "coverage_ci_fraction":[b.coverage.lower_fraction,b.coverage.upper_fraction],
        "unclipped_coverage_ci_fraction":b.raw_coverage_bounds})));
    json!({"policy":CALENDAR_DEPENDENCE_VERSION,"bandwidth_slots":CALENDAR_BANDWIDTHS,
        "seed":STUDY_BOOTSTRAP_SEED,"replicates_per_bandwidth":STUDY_BOOTSTRAP_REPLICATES,
        "strata":strata,"sensitivity_intervals":bands,
        "reason_counts":"within selection prefix; fields can overlap; quota-unused slots are separate",
        "population":"verifiable paired outcomes; availability and weak-dependence assumptions apply"})
}
fn bump(map: &mut BTreeMap<String, usize>, reason: InputReason) {
    if reason != InputReason::None {
        *map.entry(format!("{reason:?}")).or_insert(0) += 1;
    }
}
