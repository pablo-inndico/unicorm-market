//! Unified external analytical dispatcher; no domain calculations.
use super::*;
use v2_analysis_contracts::{AnalysisPublicationPort, BookReadContext};
mod adaptive;
pub(crate) fn respond(
    line: &str,
    state: &Mutex<RuntimeState>,
    cache: &Mutex<LaneCache>,
    reader: &crate::analysis_provider::NativeReader,
) -> String {
    let result = (|| {
        if line.starts_with("ANALYSIS_EDIT|") && !adaptive::stage(line, state)? {
            let edit = decode_book_edit(line)?;
            let (before, horizon, fast) = {
                let state = state.try_lock().map_err(|_| "runtime control busy")?;
                if state.settings.try_session_state() != Some(v2_runtime_core::SessionState::Closed)
                {
                    return Err("book settings locked while session OPEN or busy".into());
                }
                if state.staged.book_analysis.band_edges_bps.len() > 8 {
                    return Err("oversized staged book policy".into());
                }
                (
                    state.staged.book_analysis.clone(),
                    state.staged.operation_horizon_us,
                    state.staged.operation_profile().policy.fast_window_us,
                )
            };
            let next = edit.prepare(&before, fast)?;
            let mut state = state.try_lock().map_err(|_| "runtime control busy")?;
            if state.settings.try_session_state() != Some(v2_runtime_core::SessionState::Closed)
                || state.staged.book_analysis != before
                || state.staged.operation_horizon_us != horizon
            {
                return Err("settings changed during edit; retry".into());
            }
            state.staged.book_analysis = next;
        }
        let (mut view, applied, source, streaming, route, learning) = {
            let state = state.try_lock().map_err(|_| "runtime control busy")?;
            let mut view = BookView::empty("WARMING", "awaiting analytical publication");
            view.assessed_at_us = crate::now_us();
            view.session_open = state.settings.try_session_state().ok_or("settings busy")?
                == v2_runtime_core::SessionState::Open;
            view.staged = BookPolicyWire::from(&state.staged.book_analysis);
            let applied = state.runtime.applied_settings_snapshot().cloned();
            let learning = v2_analysis_contracts::operator_adaptive::AdaptiveView::new(
                applied.as_ref(),
                state.staged.adaptive_model,
                view.session_open,
            );
            view.applied = applied
                .as_ref()
                .map(|s| BookPolicyWire::from(&s.candidate().book_analysis));
            view.applied_revision = applied.as_ref().map(|s| s.revision());
            view.applied_fingerprint = applied.as_ref().map(|s| s.fingerprint());
            view.pair = state.staged.pair().as_str().into();
            let source = state.runtime.market_source_state();
            let streaming = state.market_enabled
                && state.market_status.as_ref().is_some_and(|a| {
                    a.state == ConnectionState::Streaming
                        && a.source_generation == source.source_generation
                });
            (
                view,
                applied,
                source,
                streaming,
                state
                    .market_status
                    .as_ref()
                    .map_or_else(String::new, |a| a.source.clone()),
                learning,
            )
        };
        if !applied
            .as_ref()
            .is_some_and(|s| s.candidate().book_analysis.enabled)
        {
            view.status = "DISABLED".into();
            view.reason = "enable book analysis, then Apply while CLOSED".into();
        } else if !streaming || source.validity != v2_runtime_core::BookValidity::Valid {
            view.status = "UNAVAILABLE".into();
            view.reason = "public canonical book is not currently authoritative".into();
        } else if view
            .assessed_at_us
            .checked_sub(source.received_at_us)
            .is_none_or(|age| age > applied.as_ref().unwrap().candidate().stale_after_us)
        {
            view.status = "STALE".into();
            view.reason = "canonical book freshness expired".into();
        } else if let Ok(cache) = cache.try_lock() {
            view.metrics = cache.metrics.clone();
            if cache
                .settings
                .as_ref()
                .zip(applied.as_ref())
                .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
            {
                view.status = cache.status.into();
                view.reason = cache.reason.clone();
                if cache.snapshot.is_some() {
                    let context = BookReadContext {
                        settings: applied.as_ref().unwrap().clone(),
                        source,
                        route,
                        as_of_us: view.assessed_at_us,
                    };
                    match cache.book(&context) {
                        Ok(snapshot) => projection::fill(&mut view, &snapshot),
                        Err(e) => {
                            view.status = "UNAVAILABLE".into();
                            view.reason = format!("analytical publication rejected: {e:?}");
                        }
                    }
                }
            } else if cache.status == "BUDGET" {
                view.status = "BUDGET".into();
                view.reason = cache.reason.clone();
            }
        } else {
            view.status = "UNAVAILABLE".into();
            view.reason = "analytical cache busy; runtime continues".into();
        }
        let mut assessment = if let Some(settings) = applied.clone() {
            let authority = super::cache::CurrentAuthority {
                settings,
                source,
                fence: reader.stable_fence(),
                enabled: streaming,
                assessed_at_us: view.assessed_at_us,
            };
            super::attachment::capture(cache, &authority, || current(state, reader))
        } else {
            v2_analysis_contracts::analysis_channel::AnalysisAssessmentView::unavailable(
                "DISABLED",
                v2_analysis_contracts::InputReason::NotAdmitted,
                source.source_generation,
                source.sequence,
            )
        };
        adaptive::attach(
            cache,
            &mut assessment,
            learning,
            applied.as_ref(),
            view.assessed_at_us,
        );
        use v2_analysis_contracts::analysis_channel::*;
        encode_analysis(&AnalysisEnvelope {
            schema_version: 1,
            measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            assessed_at_us: view.assessed_at_us,
            settings_revision: view.applied_revision,
            settings_fingerprint: view.applied_fingerprint,
            sections: AnalysisSections {
                book: Some(view),
                assessment: Some(assessment),
            },
        })
    })();
    result.unwrap_or_else(|e: String| format!("ERROR|{e}"))
}

fn current(
    state: &Mutex<RuntimeState>,
    reader: &crate::analysis_provider::NativeReader,
) -> Option<super::cache::CurrentAuthority> {
    let state = state.try_lock().ok()?;
    let settings = state.runtime.applied_settings_snapshot()?.clone();
    let source = state.runtime.market_source_state();
    let enabled = state.market_enabled
        && state.market_status.as_ref().is_some_and(|s| {
            s.state == ConnectionState::Streaming
                && s.source_generation == source.source_generation
                && s.symbol == settings.pair().as_str()
        });
    Some(super::cache::CurrentAuthority {
        settings,
        source,
        fence: reader.stable_fence(),
        enabled,
        assessed_at_us: crate::now_us(),
    })
}
