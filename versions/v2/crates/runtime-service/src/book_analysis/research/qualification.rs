//! One bounded real input/maturity proof. No model fit, score selection or admission.
use super::super::{learning::driver::capture_native, reference::ReferenceCursor};
use super::*;
use serde_json::json;
mod receipt;
use v2_market_analysis::{ForwardEvaluator, admit_analysis_inputs, select_baseline_features};
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
pub(super) fn run(
    state: Weak<Mutex<RuntimeState>>,
    cache: Arc<Mutex<LaneCache>>,
    reader: NativeReader,
    directory: PathBuf,
    start: Option<u64>,
) -> Result<(), String> {
    let start = start.ok_or("MISSING_QUALIFICATION_START")?;

    let mut sink = sink::StudySink::new(&directory, 4 * 1024 * 1024).map_err(err)?;
    let settings = loop {
        if crate::now_us().saturating_sub(start) > 30_000_000 {
            return Err("SETTINGS_STARTUP_TIMEOUT".into());
        }
        if let Some(root) = state.upgrade() {
            if let Ok(s) = root.try_lock() {
                if let Some(p) = s.runtime.applied_settings_snapshot() {
                    break p.clone();
                }
            }
        } else {
            return Err("RUNTIME_RETIRED".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    if crate::evidence_resources::get() != LIVE_STUDY_RESOURCES {
        return Err("RESOURCE_SCOPE_MISMATCH".into());
    }
    let (end, plan) = qualification_plan(settings.clone(), start, crate::now_us())?;
    let mut eval = ForwardEvaluator::new(plan).map_err(err)?;
    let mut cursor = ReferenceCursor::default();
    let header = json!({"schema":"c1-native-qualification-v2","start_us":start,"end_us":end,
        "settings_revision":settings.revision(),"settings_fingerprint":settings.fingerprint(),
        "horizon_us":settings.candidate().operation_horizon_us,"resource_policy":LIVE_STUDY_RESOURCES.version(),
        "raw_archive":false,"predictive_admission":false,"question":"native C1 input and causal H maturity only"});
    sink.append("header.json", &serde_json::to_vec(&header).map_err(err)?)
        .map_err(err)?;
    let mut recorded = 0;
    let mut labels = Vec::<u8>::with_capacity(4096);
    let mut last_status = 0;
    let mut previous = start;
    let mut loss = None;
    let mut healthy = start;
    let mut unavailable = 0_u64;
    let mut reasons = [
        "Warming".to_string(),
        "Warming".into(),
        "Warming".into(),
        "Warming".into(),
        "Warming".into(),
        "Warming".into(),
    ];
    let mut quality = serde_json::Value::Null;
    let mut evidence = serde_json::Value::Null;
    let mut stopped = None;
    let mut canonical_generation = 0;
    loop {
        let now = crate::now_us();
        if now < previous {
            return Err("CLOCK_REVERSED".into());
        }
        previous = now;
        let epoch = reader.loss_epoch();
        let changed = epoch.is_none() || loss.is_some_and(|old| Some(old) != epoch);
        if let Some(e) = epoch {
            loss = Some(e);
        }
        if changed {
            eval.suspend_reference(now).map_err(err)?;
            cursor.suspend(now);
        }
        let a = state.upgrade().and_then(|root| {
            root.try_lock().ok().and_then(|s| {
                Some(CurrentAuthority {
                    settings: s.runtime.applied_settings_snapshot()?.clone(),
                    source: s.runtime.market_source_state(),
                    fence: reader.stable_fence(),
                    enabled: s.market_enabled,
                    assessed_at_us: now,
                })
            })
        });
        if let Some(a) = a {
            canonical_generation = a.source.source_generation;
            if !Arc::ptr_eq(&settings, &a.settings) {
                return Err("APPLIED_SETTINGS_REPLACED".into());
            }
            let fresh = now
                .checked_sub(a.source.received_at_us)
                .is_some_and(|age| age <= settings.candidate().stale_after_us);
            let safe = epoch.is_some()
                && a.enabled
                && fresh
                && a.source.validity == v2_runtime_core::BookValidity::Valid;
            if safe {
                healthy = now;
            }
            if !safe {
                eval.suspend_reference(now).map_err(err)?;
                cursor.suspend(now);
            }
            if now.saturating_sub(healthy) > 30_000_000 {
                stopped = Some("SOURCE_UNAVAILABLE");
            }
            if safe && stopped.is_none() && now < end {
                match capture_native(&cache, &a, &reader, crate::now_us) {
                    Ok((input, c)) => {
                        if reader.loss_epoch() != epoch {
                            eval.suspend_reference(c.as_of_us).map_err(err)?;
                            cursor.suspend(c.as_of_us);
                            continue;
                        }
                        if cursor.is_new(&input, &c).map_err(err)? {
                            quality = export::native_quality(&input);
                            if let Some(p) = input.context.as_ref().and_then(|p| p.sampled.as_ref())
                            {
                                evidence = receipt::proof(p);
                            }
                            match eval.observe(input.clone(), &c) {
                                Ok(()) => {
                                    let selected = admit_analysis_inputs(input, &c).map_err(err)?;
                                    reasons = std::array::from_fn(|k| {
                                        format!("{:?}", selected.metrics[k].reason)
                                    });
                                    if let Ok(v) =
                                        select_baseline_features(selected, &FeatureSchema::c1(), &c)
                                    {
                                        let i = eval.register_origin(None).map_err(err)?;
                                        let row = &eval.rows()[i];
                                        let sources:Vec<_>=c.sources.iter().map(|s|json!({"owner":format!("{:?}",s.owner),"route":s.route,
                                            "instrument":s.instrument,"generation":s.generation,"sequence":s.sequence})).collect();
                                        sink.append("origins.jsonl",&serde_json::to_vec(&json!({"type":"native_origin","index":i,
                                            "origin_us":row.origin_us,"deadline_us":row.deadline_us,"reference":point(row.origin),
                                            "features":v.values,"sources":sources,"same_settings_arc":Arc::ptr_eq(&settings,&v.selection.input.settings),
                                            "sampled_proof":evidence,"selection":receipt::selection(&v.selection)})).map_err(err)?).map_err(err)?;
                                        labels.push(0);
                                        recorded += 1;
                                    }
                                }
                                Err(_) => unavailable += 1,
                            }
                        } else {
                            eval.advance(c.as_of_us).map_err(err)?;
                        }
                    }
                    Err(InputReason::Capacity | InputReason::OutOfOrder) => {
                        unavailable += 1;
                        if reader.loss_epoch() != epoch {
                            eval.suspend_reference(now).map_err(err)?;
                            cursor.suspend(now);
                        } else {
                            eval.advance(now).map_err(err)?;
                        }
                    }
                    Err(e) => return Err(format!("NATIVE_CAPTURE_{e:?}")),
                }
            } else {
                eval.suspend_reference(now).map_err(err)?;
                cursor.suspend(now);
            }
        } else {
            eval.suspend_reference(now).map_err(err)?;
            cursor.suspend(now);
        }
        let mature = eval
            .rows()
            .iter()
            .filter(|r| matches!(r.state, EvaluationLabelState::Matured(_)))
            .count();
        let done = mature > 0 || now >= end || stopped.is_some();
        if done || now.saturating_sub(last_status) >= 1_000_000 {
            for (i, row) in eval.rows().iter().enumerate() {
                let code = match row.state {
                    EvaluationLabelState::Pending => 0,
                    EvaluationLabelState::Matured(_) => 1,
                    _ => 2,
                };
                if labels[i] == code {
                    continue;
                }
                sink.append("labels.jsonl",&serde_json::to_vec(&json!({"type":"terminal_label","index":i,
                    "state":format!("{:?}",row.state),"endpoint":row.endpoint.map(point),"deadline_us":row.deadline_us,
                    "return_bps":if let EvaluationLabelState::Matured(y)=row.state {Some(y.return_bps)}else{None}})).map_err(err)?).map_err(err)?;
                labels[i] = code;
            }
            let state = if mature > 0 {
                "PROOF_PASSED"
            } else if done {
                "INCONCLUSIVE"
            } else {
                "WARMING_OR_EVALUATING"
            };
            let status = json!({"schema":"c1-native-qualification-v2","state":state,"terminal":done,"assessed_at_us":crate::now_us(),
                "end_us":end,"recorded":recorded,"c1_eligible":recorded,"mature":mature,
                "pending":eval.rows().iter().filter(|r|r.state==EvaluationLabelState::Pending).count(),"unavailable":unavailable,
                "last_input_reasons":reasons,"native_quality":quality,"sampled_proof":evidence,
                "settings_revision":settings.revision(),"settings_fingerprint":settings.fingerprint(),
                "canonical_generation":canonical_generation,"horizon_us":settings.candidate().operation_horizon_us,"requested_bytes":eval.requested_bytes().map_err(err)?,
                "disk_bytes":sink.requested_disk_bytes(),"predictive_admission":false,
                "reason":stopped.unwrap_or(if mature>0 {"C1_ORIGIN_MATURED_WITH_REAL_PREDEADLINE_ENDPOINT"}else{"WAITING_FOR_NATIVE_SUPPORT"})});
            sink.status(&serde_json::to_vec(&status).map_err(err)?)
                .map_err(err)?;
            last_status = now;
            if done {
                sink.seal(&serde_json::to_vec(&status).map_err(err)?)
                    .map_err(err)?;
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
fn point(p: EvaluationReference) -> serde_json::Value {
    export::endpoint(Some(p))
}
fn qualification_plan(
    settings: v2_runtime_core::SharedSettingsSnapshot,
    start: u64,
    now: u64,
) -> Result<(u64, ForwardEvaluationPlan), String> {
    if now < start || now - start > 30_000_000 {
        return Err("INVALID_QUALIFICATION_START".into());
    }
    if settings.pair().as_str() != "BTCUSDT"
        || settings.candidate().operation_horizon_us != 600_000_000
        || !settings.candidate().book_analysis.enabled
        || !settings.candidate().adaptive_model.enabled
        || settings.candidate().dataset_policy.enabled
        || settings
            .candidate()
            .observation_policy
            .companion_recording_enabled
    {
        return Err("QUALIFICATION_SCOPE_MISMATCH".into());
    }
    let end = start
        .checked_add(85 * 60 * 1_000_000)
        .ok_or("CLOCK_RANGE")?;
    let fit_end = end
        .checked_add(settings.candidate().operation_horizon_us + 1)
        .ok_or("CLOCK_RANGE")?;
    Ok((
        end,
        ForwardEvaluationPlan {
            schema_version: FORWARD_EVALUATION_SCHEMA_VERSION,
            settings,
            fit: EvaluationWindow {
                start_us: start,
                end_us: fit_end,
            },
            calibration: EvaluationWindow {
                start_us: fit_end,
                end_us: fit_end + 1,
            },
            test: EvaluationWindow {
                start_us: fit_end + 1,
                end_us: fit_end + 2,
            },
            max_rows: 4096,
            available_bytes: 16 * 1024 * 1024,
        },
    ))
}
#[cfg(test)]
mod clock_scope_tests {
    use super::*;
    fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
        v2_runtime_core::SettingsPort::new()
            .restore(&v2_runtime_core::FileSettingsRepository::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
            )))
            .unwrap()
            .unwrap()
    }
    #[test]
    fn c1_repair_qualification_plan_freezes_deadline_and_the_full_settings_arc() {
        let s = settings();
        let (end, p) = qualification_plan(s.clone(), 1_000_000, 1_000_100).unwrap();
        assert_eq!(end, 1_000_000 + 85 * 60 * 1_000_000);
        assert!(Arc::ptr_eq(&s, &p.settings));
        assert_eq!(p.max_rows, 4096);
        assert_eq!(p.fit.start_us, 1_000_000);
    }
    #[test]
    fn c1_repair_qualification_plan_rejects_future_or_expired_start_clocks() {
        let s = settings();
        assert!(qualification_plan(s.clone(), 1001, 1000).is_err());
        assert!(qualification_plan(s, 1000, 30_001_001).is_err());
    }
}
