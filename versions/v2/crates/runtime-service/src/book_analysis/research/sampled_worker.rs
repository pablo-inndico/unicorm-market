//! One opt-in sampled study using existing native ports, sink, registry and handoff.
use super::*;
use sampled_disposition::{Disposition, disposition};
use sampled_driver::SampledStudyDriver;
use serde_json::json;
use transport_trail::TransportTrail;
/// Longest tolerated gap in a fresh valid source or an accepted native reference.
pub(super) const NATIVE_WATCHDOG_US: u64 = 30_000_000;
fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}
fn failure(
    sink: &mut sink::StudySink,
    driver: &SampledStudyDriver,
    trail: &TransportTrail,
    at: u64,
    why: &str,
) -> String {
    let value = json!({"outcome":why,"assessed_at_us":at,"reference_acceptance":driver.diagnostics(),
        "source_transport":trail.to_json(),"predictive_admission":false});
    if let Ok(bytes) = serde_json::to_vec(&value) {
        let _ = sink.append("failure.json", &bytes);
    }
    why.into()
}
pub(super) fn run(
    state: Weak<Mutex<RuntimeState>>,
    cache: Arc<Mutex<LaneCache>>,
    reader: NativeReader,
    models: Arc<ModelRegistry>,
    directory: PathBuf,
    start: Option<u64>,
    protocol: &'static str,
) -> Result<(), String> {
    let start = start.ok_or("MISSING_STUDY_START")?;
    if crate::evidence_resources::get() != LIVE_STUDY_RESOURCES {
        return Err("STUDY_RESOURCE_POLICY_MISMATCH".into());
    }
    let settings = loop {
        let now = crate::now_us();
        if now < start || now - start > 30_000_000 {
            return Err("SETTINGS_STARTUP_TIMEOUT".into());
        }
        if let Some(root) = state.upgrade() {
            if let Ok(s) = root.try_lock() {
                if let Some(settings) = s.runtime.applied_settings_snapshot() {
                    break settings.clone();
                }
            }
        } else {
            return Err("RUNTIME_RETIRED".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let mut sink = sink::StudySink::new(&directory, 14 * 1024 * 1024).map_err(err)?;
    let mut output = export::Exporter::new();
    let mut driver =
        SampledStudyDriver::for_protocol(settings.clone(), start, protocol).map_err(err)?;
    let mut trail = TransportTrail::default();
    let calendar = protocol == CALENDAR_LIVE_STUDY_VERSION;
    let mut header = false;
    let mut healthy = start;
    let mut previous = start;
    let mut last_status = 0;
    let mut dependence_stop = false;
    loop {
        let now = crate::now_us();
        if now < previous {
            return Err("CLOCK_REVERSED".into());
        }
        previous = now;
        let Some(root) = state.upgrade() else {
            return Err(failure(&mut sink, &driver, &trail, now, "RUNTIME_RETIRED"));
        };
        let a = sampled_authority::read(&root, |s| {
            let (depth, market) = (s.market_status.as_ref(), s.futures_market_status.as_ref());
            trail.observe(depth, market, now);
            Some(CurrentAuthority {
                settings: s.runtime.applied_settings_snapshot()?.clone(),
                source: s.runtime.market_source_state(),
                fence: reader.stable_fence(),
                enabled: s.market_enabled,
                assessed_at_us: now,
            })
        });
        drop(root);
        let a = a.map_err(|why| failure(&mut sink, &driver, &trail, now, why))?;
        let mut generation = 0;
        let mut sequence = 0;
        if let Some(a) = a {
            generation = a.source.source_generation;
            sequence = a.source.sequence;
            if !Arc::ptr_eq(&a.settings, &settings) {
                return Err(failure(
                    &mut sink,
                    &driver,
                    &trail,
                    now,
                    "APPLIED_SETTINGS_REPLACED",
                ));
            }
            let fresh = now
                .checked_sub(a.source.received_at_us)
                .is_some_and(|age| age <= settings.candidate().stale_after_us);
            if a.enabled && fresh && a.source.validity == v2_runtime_core::BookValidity::Valid {
                healthy = now;
            }
            match driver.poll(&cache, &a, &reader, &models, crate::now_us) {
                Ok(Some(artifact)) => output.model(&mut sink, &artifact)?,
                Ok(None) => {}
                Err(r) if disposition(r) == Disposition::Degrade => {}
                Err(r) => {
                    return Err(failure(
                        &mut sink,
                        &driver,
                        &trail,
                        now,
                        &format!("SAMPLED_NATIVE_{r:?}"),
                    ));
                }
            }
        } else {
            driver.authority_busy(now).map_err(err)?;
        }
        if now.saturating_sub(healthy) > NATIVE_WATCHDOG_US {
            return Err(failure(
                &mut sink,
                &driver,
                &trail,
                now,
                "SOURCE_UNAVAILABLE_30S",
            ));
        }
        if driver
            .native_at
            .is_some_and(|at| now.saturating_sub(at) > NATIVE_WATCHDOG_US)
        {
            return Err(failure(
                &mut sink,
                &driver,
                &trail,
                now,
                "NATIVE_REFERENCE_UNAVAILABLE_30S",
            ));
        }
        if let Some(study) = driver.study.as_mut() {
            if !study.terminal() && study.has_irreversible_dependence_gap() {
                dependence_stop = true;
                study
                    .stop(crate::now_us(), InputReason::Discontinuous)
                    .map_err(err)?;
            }
        }
        let diagnostics = if driver.study.as_ref().is_some_and(|s| s.terminal())
            || now.saturating_sub(last_status) >= 1_000_000
        {
            driver.diagnostics()
        } else {
            serde_json::Value::Null
        };
        let Some(study) = driver.study.as_mut() else {
            if now.saturating_sub(start) > 30_000_000 {
                return Err("NATIVE_ANCHOR_TIMEOUT".into());
            }
            if now.saturating_sub(last_status) >= 1_000_000 {
                sink.status(
                    &serde_json::to_vec(
                        &json!({"state":"WAITING_NATIVE_ANCHOR","assessed_at_us":now,
                    "protocol":protocol,"settings_revision":settings.revision(),
                    "settings_fingerprint":settings.fingerprint(),"predictive_admission":false,
                    "reference_acceptance":diagnostics}),
                    )
                    .map_err(err)?,
                )
                .map_err(err)?;
                last_status = now;
            }
            std::thread::sleep(Duration::from_millis(25));
            continue;
        };
        if !header {
            sink.append("header.json", &serde_json::to_vec(&json!({"schema":if calendar {"native-live-procedure-calendar-v3"} else {"native-live-procedure-sampled-v2"},
                "origin_mode":"actual-native-runtime","process_start_us":start,
                "start_us":study.protocol().timeline().fit.start_us,"end_us":study.protocol().timeline().test.end_us,
                "protocol":protocol,"settings_revision":settings.revision(),
                "settings_fingerprint":settings.fingerprint(),"settings_record":"../settings.snapshot",
                "native_schema":format!("{:?}",FeatureSchema::c1()),"required_counts":STUDY_TEST_ROWS,
                "scope_layout":["window_us","quality_window_us","previous_sequence","temporal_coverage_bps","sample_coverage_bps","region"],
                "region_layout":["bid_levels","ask_levels","farthest_bid","farthest_ask"],
                "resource_policy":LIVE_STUDY_RESOURCES.version(),"raw_recording":false,"model_leases_retained":false,
                "dependence_epochs":if calendar {"actual-epochs-retained-calendar-inference"} else {"all-three-route-generation-tuples"},
                "inference_policy":if calendar {Some(CALENDAR_DEPENDENCE_VERSION)} else {None},
                "calendar_bandwidth_slots":if calendar {Some(CALENDAR_BANDWIDTHS)} else {None},
                "short_closed_run":if calendar {"retained-at-original-calendar-distance"} else {"terminal-inconclusive"}})).map_err(err)?).map_err(err)?;
            header = true;
        }
        if study.terminal() || now.saturating_sub(last_status) >= 1_000_000 {
            output.delta(&mut sink, study)?;
            let at = crate::now_us();
            let mut status = export::Exporter::status(
                study,
                at,
                generation,
                sequence,
                sink.requested_disk_bytes(),
            );
            status["protocol"] = json!(protocol);
            status["reference_acceptance"] = diagnostics.clone();
            status["native_quality"] = driver.quality.clone();
            status["last_successful_native_capture_us"] = json!(driver.native_at);
            status["native_capture_age_us"] = json!(driver.native_at.map(|t| at.saturating_sub(t)));
            status["irreversible_dependence_stop"] = json!(dependence_stop);
            status["source_transport"] = trail.to_json();
            sink.status(&serde_json::to_vec(&status).map_err(err)?)
                .map_err(err)?;
            last_status = at;
        }
        if study.terminal() {
            let mut report = export::Exporter::report(study, crate::now_us());
            report["protocol"] = json!(protocol);
            report["reference_acceptance"] = diagnostics;
            report["irreversible_dependence_stop"] = json!(dependence_stop);
            sink.seal(&serde_json::to_vec(&report).map_err(err)?)
                .map_err(err)?;
            if study.state() == LiveStudyState::Accepted {
                let proof = study
                    .qualification()
                    .cloned()
                    .ok_or("MISSING_ACCEPTED_QUALIFICATION")?;
                drop(driver);
                drop(output);
                handoff::verify(&state, &cache, &reader, &models, &settings, proof)?;
                sink.status(&serde_json::to_vec(&json!({"state":"ACCEPTED_HANDOFF","terminal":true,
                    "protocol":protocol,"predictive_admission":true,"assessed_at_us":crate::now_us(),
                    "research_retired":true,"service_continues":true,"runtime_restart_admission":false})).map_err(err)?).map_err(err)?;
            }
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
