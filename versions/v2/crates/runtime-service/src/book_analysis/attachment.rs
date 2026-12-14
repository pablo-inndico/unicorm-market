//! Copy already qualified output outside cache guards; never wait or calculate metrics.
use super::cache::{CurrentAuthority, LaneCache};
use std::sync::{Arc, Mutex};
use v2_analysis_contracts::{analysis_channel::*, operator_explanation::project_explanation, *};
pub fn capture(
    cache: &Mutex<LaneCache>,
    c: &CurrentAuthority,
    current: impl FnOnce() -> Option<CurrentAuthority>,
) -> AnalysisAssessmentView {
    let mut view = AnalysisAssessmentView::unavailable(
        "UNAVAILABLE",
        InputReason::MissingInput,
        c.source.source_generation,
        c.source.sequence,
    );
    if !c.settings.candidate().book_analysis.enabled {
        view.status = "DISABLED".into();
        view.reason = "NOT_ADMITTED".into();
        view.message = "Enable analysis in Settings / F10, then Apply while CLOSED.".into();
        return view;
    }
    if !c.enabled || c.source.validity != v2_runtime_core::BookValidity::Valid {
        view.message = "Public canonical book is not currently authoritative.".into();
        return view;
    }
    let Some(age) = c.assessed_at_us.checked_sub(c.source.received_at_us) else {
        return view;
    };
    if age > c.settings.candidate().stale_after_us {
        return failure(view, "STALE", InputReason::Stale);
    }
    let (result, models, epoch) = match cache.try_lock() {
        Ok(cache) => {
            if cache
                .models
                .as_ref()
                .is_some_and(|r| r.epoch() != Some(cache.model_epoch))
            {
                return failure(view, "SUPERSEDED", InputReason::OutOfOrder);
            }
            let mut m = AnalysisMetricsView::from(&cache.analysis_latency);
            m.dispatch_age_us = cache.dispatch_age_us;
            m.owned_bytes = cache.analysis_owned_bytes;
            m.coalesced = cache.coalesced;
            m.rejected = cache.rejected;
            view.metrics = Some(m);
            (
                cache
                    .analytical(c, c.assessed_at_us)
                    .map_err(|r| (cache.analysis_status, r)),
                cache.models.clone(),
                cache.model_epoch,
            )
        }
        Err(_) => {
            view.message = "Analytical cache busy; runtime continues.".into();
            return view;
        }
    };
    let value = match result {
        Ok(v) => v,
        Err((status, r)) => {
            return failure(
                view,
                if status == "ADVISORY" {
                    "UNAVAILABLE"
                } else {
                    status
                },
                r,
            );
        }
    };
    let projected = match project_explanation(&value.explanation) {
        Ok(v) => v,
        Err(r) => return failure(view, "UNAVAILABLE", r),
    };
    let valid = current().is_some_and(|n| {
        n.enabled
            && Arc::ptr_eq(&n.settings, &value.settings)
            && n.source == c.source
            && n.fence == c.fence
            && n.fence.is_some()
            && n.assessed_at_us >= c.assessed_at_us
            && n.assessed_at_us
                .checked_sub(n.source.received_at_us)
                .is_some_and(|age| age <= n.settings.candidate().stale_after_us)
            && projected
                .expires_at_us
                .is_none_or(|t| n.assessed_at_us <= t)
    });
    let _model_guard = models.as_ref().and_then(|r| r.guard_epoch(epoch));
    if !valid || models.is_some() && _model_guard.is_none() {
        return failure(view, "SUPERSEDED", InputReason::OutOfOrder);
    }
    view.status = "ADVISORY".into();
    view.reason = "NONE".into();
    view.message =
        "Current cached assessment; descriptive evidence does not approve a trade.".into();
    view.explanation = Some(projected);
    view
}
fn failure(mut v: AnalysisAssessmentView, status: &str, r: InputReason) -> AnalysisAssessmentView {
    let (code, text) = explanation_reason(r);
    v.status = status.into();
    v.reason = code.into();
    v.message = text.into();
    v.explanation = None;
    v
}
