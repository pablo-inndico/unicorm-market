use super::super::learning::driver::capture_native;
use super::*;
use export::Exporter;
use serde_json::json;
fn io(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub(super) fn run(
    state: Weak<Mutex<RuntimeState>>,
    cache: Arc<Mutex<LaneCache>>,
    reader: NativeReader,
    models: Arc<ModelRegistry>,
    directory: PathBuf,
    start: Option<u64>,
) -> Result<(), String> {
    if crate::evidence_resources::get() != LIVE_STUDY_RESOURCES {
        return Err("STUDY_RESOURCE_POLICY_MISMATCH".into());
    }
    let start = start.ok_or("MISSING_STUDY_START")?;
    let now = crate::now_us();
    if now < start || now - start > 30_000_000 {
        return Err("INVALID_STUDY_START".into());
    }
    // Reserve two MiB of the aggregate disk cap for source manifests and supervision.
    let mut sink = sink::StudySink::new(&directory, 14 * 1024 * 1024).map_err(io)?;
    let settings = loop {
        if crate::now_us().saturating_sub(start) > 30_000_000 {
            return Err("STUDY_SETTINGS_STARTUP_TIMEOUT".into());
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
    let protocol = FrozenStudyProtocol::live_clock(settings.clone(), start, 16 * 1024 * 1024)
        .map_err(|e| format!("{e:?}"))?;
    let mut study = LiveProcedureStudy::new(protocol.clone()).map_err(|e| format!("{e:?}"))?;
    let header = json!({"schema":"native-live-procedure-v1","origin_mode":"actual-native-runtime",
        "start_us":start,"end_us":protocol.timeline().test.end_us,"protocol":LIVE_STUDY_VERSION,
        "settings_revision":settings.revision(),"settings_fingerprint":settings.fingerprint(),
        "settings_record":"../settings.snapshot","native_schema":format!("{:?}",FeatureSchema::c1()),
        "scope_layout":["window_us","quality_window_us","previous_sequence","temporal_coverage_bps","sample_coverage_bps","region"],
        "region_layout":["bid_levels","ask_levels","farthest_bid","farthest_ask"],
        "resource_policy":LIVE_STUDY_RESOURCES.version(),"executed_flow_capacity":LIVE_STUDY_RESOURCES.executed_flow_capacity(),
        "required_counts":STUDY_TEST_ROWS,"raw_recording":false,"model_leases_retained":false});
    sink.append("header.json", &serde_json::to_vec(&header).map_err(io)?)
        .map_err(io)?;
    let mut output = Exporter::new();
    let mut last_status = 0;
    let mut generation = None;
    let mut loss = None;
    let mut epochs: Vec<SourceWatermark> = Vec::new();
    let mut healthy = start;
    let mut previous_clock = now;
    let mut quality = serde_json::Value::Null;
    let mut native_at = None;
    while let Some(root) = state.upgrade() {
        let now = crate::now_us();
        if now < previous_clock {
            return Err(format!(
                "CLOCK_REVERSED previous={previous_clock} actual={now}"
            ));
        }
        previous_clock = now;
        let a = root.try_lock().ok().and_then(|s| {
            Some(CurrentAuthority {
                settings: s.runtime.applied_settings_snapshot()?.clone(),
                source: s.runtime.market_source_state(),
                fence: reader.stable_fence(),
                enabled: s.market_enabled,
                assessed_at_us: now,
            })
        });
        drop(root);
        let Some(a) = a else {
            std::thread::sleep(Duration::from_millis(25));
            continue;
        };
        if !Arc::ptr_eq(&a.settings, &settings) {
            study
                .stop(now, InputReason::ForeignSettings)
                .map_err(|e| format!("{e:?}"))?;
        }
        if !study.terminal() {
            let revoked = generation.is_some_and(|g| g != a.source.source_generation)
                || a.fence.is_some_and(|f| loss.is_some_and(|n| n != f.loss));
            generation = Some(a.source.source_generation);
            if let Some(f) = a.fence {
                loss = Some(f.loss);
            }
            if a.enabled && a.source.validity == v2_runtime_core::BookValidity::Valid {
                healthy = now;
            }
            if !a.enabled && now - start > 30_000_000 || now.saturating_sub(healthy) > 30_000_000 {
                study
                    .stop(now, InputReason::MissingInput)
                    .map_err(|e| format!("{e:?}"))?;
            } else if revoked {
                let _ = study.invalidate(now, InputReason::GenerationChanged);
            } else if a.enabled && a.source.validity == v2_runtime_core::BookValidity::Valid {
                match capture_native(&cache, &a, &reader, crate::now_us) {
                    Ok((input, c)) => {
                        native_at = Some(c.as_of_us);
                        if now.saturating_sub(last_status) >= 1_000_000 {
                            quality = export::native_quality(&input);
                        }
                        let changed = !epochs.is_empty()
                            && epochs.iter().any(|old| {
                                !c.sources.iter().any(|new| {
                                    new.owner == old.owner
                                        && new.route == old.route
                                        && new.instrument == old.instrument
                                        && new.generation == old.generation
                                })
                            });
                        if changed {
                            let _ = study.invalidate(c.as_of_us, InputReason::GenerationChanged);
                        }
                        epochs = c.sources.clone();
                        if !study.terminal() {
                            let model = models.lease(&settings, c.as_of_us);
                            // Prepare optional artifact bytes while leased, then release before disk I/O.
                            let archive = model
                                .as_ref()
                                .filter(|m| !output.knows(m.model.artifact().digest()))
                                .map(|m| m.model.artifact().artifact().clone());
                            let outcome = study.observe(
                                input,
                                &c,
                                model.as_ref().map(|m| &m.model),
                                crate::now_us,
                            );
                            drop(model);
                            drop(c);
                            if let Some(a) = archive {
                                output.model(&mut sink, &a)?;
                            }
                            if let Err(StudyError::Input(
                                reason @ (InputReason::ForeignSettings
                                | InputReason::Capacity
                                | InputReason::UnsupportedSchema),
                            )) = outcome
                            {
                                study
                                    .stop(crate::now_us(), reason)
                                    .map_err(|e| format!("{e:?}"))?;
                            }
                        }
                    }
                    Err(reason) => {
                        if revokes_pending(reason) {
                            let _ = study.invalidate(now, reason);
                        } else {
                            let _ = study.unavailable_input(now, reason);
                        }
                    }
                }
            } else {
                let _ = study.invalidate(now, InputReason::InvalidBook);
            }
        }
        if study.terminal() || now.saturating_sub(last_status) >= 1_000_000 {
            output.delta(&mut sink, &study)?;
            let published_at = crate::now_us();
            if published_at < now {
                return Err("CLOCK_REVERSED_DURING_EXPORT".into());
            }
            let mut status = Exporter::status(
                &study,
                published_at,
                a.source.source_generation,
                a.source.sequence,
                sink.requested_disk_bytes(),
            );
            status["native_quality"] = quality.clone();
            status["last_successful_native_capture_us"] = json!(native_at);
            status["native_capture_age_us"] =
                json!(native_at.map(|t| published_at.saturating_sub(t)));
            sink.status(&serde_json::to_vec(&status).map_err(io)?)
                .map_err(io)?;
            last_status = published_at;
        }
        if study.terminal() {
            let report = Exporter::report(&study, now);
            sink.seal(&serde_json::to_vec(&report).map_err(io)?)
                .map_err(io)?;
            if study.state() == LiveStudyState::Accepted {
                let proof = study
                    .qualification()
                    .cloned()
                    .ok_or("MISSING_ACCEPTED_QUALIFICATION")?;
                // Rows/models are retired before normal inference consumes the tiny capability.
                drop(study);
                drop(output);
                handoff::verify(&state, &cache, &reader, &models, &settings, proof)?;
                sink.status(&serde_json::to_vec(&json!({"state":"ACCEPTED_HANDOFF","terminal":true,
                    "predictive_admission":true,"assessed_at_us":crate::now_us(),"research_retired":true,
                    "service_continues":true,"runtime_restart_admission":false})).map_err(io)?).map_err(io)?;
            }
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err("RUNTIME_RETIRED".into())
}
