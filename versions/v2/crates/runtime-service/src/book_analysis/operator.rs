//! Unified external analytical dispatcher; no domain calculations.
use super::*;
use v2_analysis_contracts::{AnalysisPublicationPort, BookReadContext};
pub(crate) fn respond(line: &str, state: &Mutex<RuntimeState>, cache: &Mutex<LaneCache>) -> String {
    let result = (|| {
        if line.starts_with("ANALYSIS_EDIT|") {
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
        let (mut view, applied, source, streaming, route) = {
            let state = state.try_lock().map_err(|_| "runtime control busy")?;
            let mut view = BookView::empty("WARMING", "awaiting analytical publication");
            view.assessed_at_us = crate::now_us();
            view.session_open = state.settings.try_session_state().ok_or("settings busy")?
                == v2_runtime_core::SessionState::Open;
            view.staged = BookPolicyWire::from(&state.staged.book_analysis);
            let applied = state.runtime.applied_settings_snapshot().cloned();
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
        encode_book_view(&view)
    })();
    result.unwrap_or_else(|e: String| format!("ERROR|{e}"))
}
