//! One nonwaiting aggregate commit to the pre-existing cache.
use super::*;
impl CompositionLane {
    /// No queued payload: repeat only the terminal failure for this exact key.
    pub(super) fn replay_failure(
        &self,
        book: &BookInput,
        now: u64,
        terminal: SuppressedJob,
        authority: Option<CurrentAuthority>,
    ) {
        let fence = terminal.0.0;
        let valid = self.model_epoch_current()
            && authority.is_some_and(|a| {
                a.enabled
                    && a.assessed_at_us >= now
                    && Arc::ptr_eq(&a.settings, &book.settings)
                    && a.source == book.market.source_state()
                    && a.fence == fence
                    && fence.is_some()
                    && self.reader.stable_fence() == fence
                    && a.assessed_at_us
                        .checked_sub(a.source.received_at_us)
                        .is_some_and(|age| age <= a.settings.candidate().stale_after_us)
            });
        if let Ok(mut c) = self.cache.try_lock() {
            let orphaned = c.running_since_us.take().is_some();
            if orphaned {
                c.rejected = c.rejected.saturating_add(1);
            }
            // The lost book draft is not recoverable; never relabel old payload.
            if orphaned || !valid {
                c.snapshot = None;
                c.status = "UNAVAILABLE";
                c.reason =
                    "Analytical completion was not published; no cached book payload.".into();
            }
            c.settings = valid.then(|| book.settings.clone());
            c.analysis = None;
            c.analysis_status = if valid { terminal.1 } else { "SUPERSEDED" };
            c.analysis_reason = if valid {
                terminal.2
            } else {
                InputReason::OutOfOrder
            };
            c.fence = valid.then_some(fence).flatten();
            c.source = valid.then(|| book.market.source_state());
            c.current_sources.clear();
            c.analysis_latency = self.latency.distribution();
            c.dispatch_age_us = self.dispatch_age_us;
            c.analysis_owned_bytes = self.owned_bytes;
        }
    }
    pub(super) fn finish(
        &self,
        draft: Option<BookPublication>,
        mut result: Option<Arc<AnalysisComposition>>,
        identity: Option<(Option<NativeFence>, v2_runtime_core::MarketSourceState)>,
        sources: Option<Vec<SourceWatermark>>,
        mut status: &'static str,
        mut reason: InputReason,
    ) {
        let _model_guard = self
            .models
            .as_ref()
            .and_then(|r| r.guard_epoch(self.model_epoch));
        if self.models.is_some() && _model_guard.is_none() {
            result = None;
            status = "SUPERSEDED";
            reason = InputReason::OutOfOrder;
        }
        if let Ok(mut c) = self.cache.try_lock() {
            c.model_epoch = self.model_epoch;
            if let Some(d) = draft {
                c.settings = d.settings;
                c.snapshot = d.snapshot;
                c.status = d.status;
                c.reason = d.reason;
                c.metrics = d.metrics;
            }
            c.analysis_latency = self.latency.distribution();
            c.dispatch_age_us = self.dispatch_age_us;
            c.analysis_owned_bytes = self.owned_bytes;
            c.analysis = result;
            c.analysis_status = status;
            c.analysis_reason = reason;
            c.running_since_us = None;
            c.fence = identity.and_then(|(f, _)| f);
            c.source = identity.map(|(_, s)| s);
            c.current_sources = sources.unwrap_or_default();
            if c.analysis.is_none() {
                c.rejected = c.rejected.saturating_add(1);
            }
        }
    }
}
