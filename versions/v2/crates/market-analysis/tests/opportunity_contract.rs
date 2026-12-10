mod estimator_common;
use std::{sync::Arc, time::Instant};
use v2_analysis_contracts::*;
use v2_market_analysis::{BaselineEstimator, prepare_baseline};
use v2_runtime_core::{MeasurementUnit, SharedSettingsSnapshot};

fn fixture(
    kind: BaselineModel,
) -> (
    Arc<AnalysisSnapshot>,
    ModelManifest,
    Arc<NativeFeatureVector>,
    AnalysisReadContext,
) {
    let (artifact, request, vector) = estimator_common::fixture(kind);
    let estimator = BaselineEstimator::new(prepare_baseline(artifact, &request).unwrap());
    let result = Arc::new(estimator.estimate(&vector, request.as_of_us).unwrap());
    let input = &vector.selection.input;
    let evidence = input.evidence.as_ref().unwrap();
    let sources = vec![
        input
            .context
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .current
            .clone(),
        evidence.executed.as_ref().unwrap().current.current.clone(),
        evidence.liquidity.as_ref().unwrap().current.current.clone(),
    ];
    let context = AnalysisReadContext {
        settings: request.settings,
        as_of_us: request.as_of_us,
        sources,
        available_bytes: ANALYSIS_TOTAL_BYTES,
    };
    (result, estimator.manifest().clone(), vector, context)
}
fn horizon(settings: &SharedSettingsSnapshot) -> ForecastHorizon {
    ForecastHorizon::ElapsedTime {
        duration_us: settings.candidate().operation_horizon_us,
    }
}
fn unavailable(result: &OpportunitySnapshot, reason: InputReason) {
    assert_eq!(result.state(), AnalysisState::Unavailable);
    assert_eq!(result.reason(), reason);
    assert!(result.estimate().is_none());
    assert!(result.analysis().is_none());
    assert_eq!(result.uncertainty(), OpportunityUncertainty::Unavailable);
    assert_eq!(result.nominal_coverage_bps(), None);
    assert_eq!(result.origin_at_us(), None);
    assert_eq!(result.outcome_at_us(), None);
    assert_eq!(result.expires_at_us(), None);
}

#[test]
fn contract_retains_the_exact_accepted_result_request_settings_and_native_quantiles() {
    for kind in [BaselineModel::B0, BaselineModel::B1, BaselineModel::C1] {
        let (result, manifest, vector, c) = fixture(kind);
        let opportunity = OpportunitySnapshot::from_analysis(
            Some(&result),
            horizon(&c.settings),
            Some(&manifest),
            Some(&vector),
            &c,
        )
        .unwrap();
        assert_eq!(opportunity.state(), AnalysisState::Available);
        assert_eq!(opportunity.reason(), InputReason::None);
        assert_eq!(opportunity.schema_version(), 1);
        assert_eq!(opportunity.return_unit(), MeasurementUnit::BasisPoints);
        assert!(Arc::ptr_eq(opportunity.settings(), &c.settings));
        assert!(Arc::ptr_eq(opportunity.analysis().unwrap(), &result));
        assert!(Arc::ptr_eq(
            opportunity.analysis().unwrap().inputs.as_ref().unwrap(),
            &vector
        ));
        assert_eq!(opportunity.estimate(), result.estimate.as_ref());
        assert_eq!(
            opportunity.uncertainty(),
            OpportunityUncertainty::TerminalQ10Q50Q90
        );
        assert_eq!(opportunity.nominal_coverage_bps(), Some(8000));
        assert_eq!(opportunity.origin_at_us(), Some(vector.as_of_us));
        assert_eq!(
            opportunity.outcome_at_us(),
            Some(vector.as_of_us + manifest.identity.horizon_us)
        );
        assert_eq!(opportunity.expires_at_us(), Some(result.expires_at_us));
        opportunity
            .validate(Some(&manifest), Some(&vector), &c)
            .unwrap();
    }
}

#[test]
fn missing_unadmitted_or_advisory_results_have_no_numerical_fallback_or_result_lease() {
    let (result, manifest, vector, c) = fixture(BaselineModel::B1);
    let missing = OpportunitySnapshot::from_analysis(
        None,
        horizon(&c.settings),
        Some(&manifest),
        Some(&vector),
        &c,
    )
    .unwrap();
    unavailable(&missing, InputReason::MissingInput);
    for disposition in [
        None,
        Some(StudyDisposition::Rejected),
        Some(StudyDisposition::Inconclusive),
    ] {
        let mut unadmitted = manifest.clone();
        if let Some(d) = disposition {
            unadmitted.admission.as_mut().unwrap().disposition = d;
        } else {
            unadmitted.admission = None;
        }
        let blocked = OpportunitySnapshot::from_analysis(
            Some(&result),
            horizon(&c.settings),
            Some(&unadmitted),
            Some(&vector),
            &c,
        )
        .unwrap();
        unavailable(&blocked, InputReason::NotAdmitted);
    }
    let absent_manifest = OpportunitySnapshot::from_analysis(
        Some(&result),
        horizon(&c.settings),
        None,
        Some(&vector),
        &c,
    )
    .unwrap();
    unavailable(&absent_manifest, InputReason::MissingArtifact);
    let mut raw = (*result).clone();
    raw.state = AnalysisState::Advisory;
    let raw = Arc::new(raw);
    let refs = Arc::strong_count(&raw);
    let advisory = OpportunitySnapshot::from_analysis(
        Some(&raw),
        horizon(&c.settings),
        Some(&manifest),
        Some(&vector),
        &c,
    )
    .unwrap();
    unavailable(&advisory, InputReason::NotAdmitted);
    assert_eq!(Arc::strong_count(&raw), refs);
    assert!(OpportunitySnapshot::unavailable(&c, InputReason::None).is_err());
}

#[test]
fn next_tick_and_other_elapsed_horizons_cannot_substitute_for_the_operation() {
    let (result, manifest, vector, c) = fixture(BaselineModel::B1);
    for wrong in [
        ForecastHorizon::NextTick,
        ForecastHorizon::ElapsedTime { duration_us: 1 },
    ] {
        let blocked = OpportunitySnapshot::from_analysis(
            Some(&result),
            wrong,
            Some(&manifest),
            Some(&vector),
            &c,
        )
        .unwrap();
        unavailable(&blocked, InputReason::WrongHorizon);
        assert_eq!(blocked.horizon(), horizon(&c.settings));
    }
    let mut wrong = manifest.clone();
    wrong.identity.horizon_us = 1;
    let blocked = OpportunitySnapshot::from_analysis(
        Some(&result),
        horizon(&c.settings),
        Some(&wrong),
        Some(&vector),
        &c,
    )
    .unwrap();
    unavailable(&blocked, InputReason::WrongHorizon);
}

#[test]
fn corrupt_expired_foreign_and_noncausal_outputs_become_explicitly_unavailable() {
    let (result, manifest, vector, c) = fixture(BaselineModel::B1);
    for case in 0..6 {
        let mut raw = (*result).clone();
        let reason = match case {
            0 => {
                raw.estimate.as_mut().unwrap().q10_bps = f64::NAN;
                InputReason::NonFinite
            }
            1 => {
                raw.estimate.as_mut().unwrap().q10_bps = 100.;
                InputReason::InvalidRange
            }
            2 => {
                raw.expires_at_us = c.as_of_us - 1;
                InputReason::Stale
            }
            3 => {
                raw.settings = Arc::new((*c.settings).clone());
                InputReason::ForeignSettings
            }
            4 => {
                raw.schema_version += 1;
                InputReason::UnsupportedSchema
            }
            _ => {
                raw.assessed_at_us += 1;
                InputReason::FutureInput
            }
        };
        let blocked = OpportunitySnapshot::from_analysis(
            Some(&Arc::new(raw)),
            horizon(&c.settings),
            Some(&manifest),
            Some(&vector),
            &c,
        )
        .unwrap();
        unavailable(&blocked, reason);
    }
    let mut wrong = manifest;
    wrong.calibration_through_us = vector.as_of_us + 1;
    wrong.admission.as_mut().unwrap().evaluated_through_us = vector.as_of_us + 2;
    let mut later = c.clone();
    later.as_of_us += 100;
    let mut raw = (*result).clone();
    raw.assessed_at_us = later.as_of_us;
    let blocked = OpportunitySnapshot::from_analysis(
        Some(&Arc::new(raw)),
        horizon(&c.settings),
        Some(&wrong),
        Some(&vector),
        &later,
    )
    .unwrap();
    unavailable(&blocked, InputReason::FutureInput);
}

#[test]
fn cached_and_new_contracts_share_current_source_and_original_request_checks() {
    let (result, manifest, vector, c) = fixture(BaselineModel::C1);
    let cached = OpportunitySnapshot::from_analysis(
        Some(&result),
        horizon(&c.settings),
        Some(&manifest),
        Some(&vector),
        &c,
    )
    .unwrap();
    for case in 0..4 {
        let mut current = c.clone();
        let reason = match case {
            0 => {
                current.sources[1].generation += 1;
                InputReason::GenerationChanged
            }
            1 => {
                current.sources[1].sequence += 1;
                InputReason::OutOfOrder
            }
            2 => {
                current.sources[1].valid = false;
                InputReason::WrongSource
            }
            _ => {
                current.settings = Arc::new((*c.settings).clone());
                InputReason::ForeignSettings
            }
        };
        assert_eq!(
            cached
                .validate(Some(&manifest), Some(&vector), &current)
                .unwrap_err(),
            reason
        );
        let blocked = OpportunitySnapshot::from_analysis(
            Some(&result),
            horizon(&current.settings),
            Some(&manifest),
            Some(&vector),
            &current,
        )
        .unwrap();
        unavailable(&blocked, reason);
    }
    let substitute = Arc::new((*vector).clone());
    let blocked = OpportunitySnapshot::from_analysis(
        Some(&result),
        horizon(&c.settings),
        Some(&manifest),
        Some(&substitute),
        &c,
    )
    .unwrap();
    unavailable(&blocked, InputReason::MissingProvenance);
}

#[test]
fn origin_endpoint_and_original_expiry_are_not_renewed_by_delayed_assembly() {
    let (result, manifest, vector, mut c) = fixture(BaselineModel::B1);
    c.as_of_us += 100;
    c.sources[1].sequence += 1; // This unselected owner cannot veto independent B1.
    let opportunity = OpportunitySnapshot::from_analysis(
        Some(&result),
        horizon(&c.settings),
        Some(&manifest),
        Some(&vector),
        &c,
    )
    .unwrap();
    assert_eq!(opportunity.state(), AnalysisState::Available);
    assert_eq!(opportunity.assessed_at_us(), c.as_of_us);
    assert_eq!(opportunity.origin_at_us(), Some(vector.as_of_us));
    assert_eq!(
        opportunity.outcome_at_us(),
        Some(vector.as_of_us + manifest.identity.horizon_us)
    );
    assert_eq!(opportunity.expires_at_us(), Some(result.expires_at_us));
    c.as_of_us = result.expires_at_us + 1;
    assert_eq!(
        opportunity
            .validate(Some(&manifest), Some(&vector), &c)
            .unwrap_err(),
        InputReason::Stale
    );
    let blocked = OpportunitySnapshot::from_analysis(
        Some(&result),
        horizon(&c.settings),
        Some(&manifest),
        Some(&vector),
        &c,
    )
    .unwrap();
    unavailable(&blocked, InputReason::Stale);
}

#[test]
fn ordered_zero_and_negative_quantiles_are_measured_values_not_fallbacks() {
    let (result, manifest, vector, c) = fixture(BaselineModel::B1);
    for (q10, q50, q90) in [(0., 0., 0.), (-3., -2., -1.)] {
        let mut raw = (*result).clone();
        raw.estimate = Some(TerminalEstimate {
            center_bps: q50,
            q10_bps: q10,
            q50_bps: q50,
            q90_bps: q90,
        });
        let raw = Arc::new(raw);
        let opportunity = OpportunitySnapshot::from_analysis(
            Some(&raw),
            horizon(&c.settings),
            Some(&manifest),
            Some(&vector),
            &c,
        )
        .unwrap();
        assert_eq!(opportunity.state(), AnalysisState::Available);
        assert_eq!(opportunity.estimate().unwrap().q50_bps, q50);
    }
}

#[test]
fn ownership_is_bounded_and_unavailable_drops_the_rejected_large_result() {
    let (result, manifest, vector, mut c) = fixture(BaselineModel::B1);
    let fit = OpportunitySnapshot::from_analysis(
        Some(&result),
        horizon(&c.settings),
        Some(&manifest),
        Some(&vector),
        &c,
    )
    .unwrap();
    c.available_bytes = fit.requested_bytes();
    assert_eq!(
        OpportunitySnapshot::from_analysis(
            Some(&result),
            horizon(&c.settings),
            Some(&manifest),
            Some(&vector),
            &c
        )
        .unwrap()
        .state(),
        AnalysisState::Available
    );
    c.available_bytes -= 1;
    let refused = OpportunitySnapshot::from_analysis(
        Some(&result),
        horizon(&c.settings),
        Some(&manifest),
        Some(&vector),
        &c,
    )
    .unwrap();
    unavailable(&refused, InputReason::Capacity);
    c.available_bytes = 1;
    assert_eq!(
        OpportunitySnapshot::unavailable(&c, InputReason::MissingInput).unwrap_err(),
        InputReason::Capacity
    );
}

#[test]
fn horizon_contract_is_bounded_without_retaining_previous_turns() {
    let (result, manifest, vector, c) = fixture(BaselineModel::C1);
    let refs = Arc::strong_count(&result);
    let mut elapsed = Vec::with_capacity(2000);
    let start = Instant::now();
    let mut bytes = 0;
    for _ in 0..2000 {
        let tick = Instant::now();
        let opportunity = OpportunitySnapshot::from_analysis(
            Some(&result),
            horizon(&c.settings),
            Some(&manifest),
            Some(&vector),
            &c,
        )
        .unwrap();
        assert_eq!(opportunity.state(), AnalysisState::Available);
        bytes = opportunity.requested_bytes();
        elapsed.push(tick.elapsed().as_micros());
    }
    assert_eq!(Arc::strong_count(&result), refs);
    elapsed.sort_unstable();
    eprintln!(
        "OPPORTUNITY samples=2000 p50_us={} p95_us={} p99_us={} max_us={} requested_bytes={} wall_us={}",
        elapsed[999],
        elapsed[1899],
        elapsed[1979],
        elapsed[1999],
        bytes,
        start.elapsed().as_micros()
    );
    assert!(start.elapsed().as_secs() < 20);
    assert!(elapsed[1899] < 5000 && elapsed[1979] < 10000);
}
