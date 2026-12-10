//! One existing cache, with an optional same-Arc analytical aggregate.
use std::sync::{Arc, Mutex};
use v2_analysis_contracts::{operator_book::BookMetrics, *};
use v2_runtime_core::{MarketSourceState, SharedSettingsSnapshot};
pub struct LaneCache {
    pub settings: Option<SharedSettingsSnapshot>,
    pub snapshot: Option<Arc<BookAnalysisSnapshot>>,
    pub status: &'static str,
    pub reason: String,
    pub metrics: BookMetrics,
    pub analysis: Option<Arc<AnalysisComposition>>,
    pub analysis_status: &'static str,
    pub analysis_reason: InputReason,
    pub running_since_us: Option<u64>,
    pub fence: Option<crate::analysis_provider::NativeFence>,
    pub source: Option<v2_runtime_core::MarketSourceState>,
    pub current_sources: Vec<SourceWatermark>,
    pub coalesced: u64,
    pub rejected: u64,
    pub analysis_latency: v2_runtime_core::LatencyDistribution,
    pub dispatch_age_us: Option<u64>,
    pub analysis_owned_bytes: usize,
    pub models: Option<Arc<v2_market_analysis::ModelRegistry>>,
    pub model_epoch: u64,
}
impl Default for LaneCache {
    fn default() -> Self {
        Self {
            settings: None,
            snapshot: None,
            status: "DISABLED",
            reason: "analysis has not been enabled".into(),
            metrics: BookMetrics::default(),
            analysis: None,
            analysis_status: "DISABLED",
            analysis_reason: InputReason::NotAdmitted,
            running_since_us: None,
            fence: None,
            source: None,
            current_sources: Vec::new(),
            coalesced: 0,
            rejected: 0,
            analysis_latency: Default::default(),
            dispatch_age_us: None,
            analysis_owned_bytes: 0,
            models: None,
            model_epoch: 0,
        }
    }
}

pub fn publish_book(
    target: &Arc<Mutex<LaneCache>>,
    settings: Option<SharedSettingsSnapshot>,
    snapshot: Option<Arc<BookAnalysisSnapshot>>,
    status: &'static str,
    reason: &str,
    metrics: &mut BookMetrics,
) {
    if let Ok(mut c) = target.try_lock() {
        c.settings = settings;
        c.snapshot = snapshot;
        c.status = status;
        c.reason = reason.chars().take(256).collect();
        c.metrics = metrics.clone();
    } else {
        metrics.publication_skips = metrics.publication_skips.saturating_add(1);
    }
}
#[derive(Clone)]
pub struct CurrentAuthority {
    pub settings: SharedSettingsSnapshot,
    pub source: MarketSourceState,
    pub fence: Option<crate::analysis_provider::NativeFence>,
    pub enabled: bool,
    pub assessed_at_us: u64,
}
impl LaneCache {
    /// Borrow only current same-Arc data. The caller uses try_lock, never waits.
    pub fn analytical(
        &self,
        c: &CurrentAuthority,
        now: u64,
    ) -> Result<Arc<AnalysisComposition>, InputReason> {
        let _model_guard = match &self.models {
            Some(r) => Some(
                r.guard_epoch(self.model_epoch)
                    .ok_or(InputReason::OutOfOrder)?,
            ),
            None => None,
        };
        if !c.enabled || !c.settings.candidate().book_analysis.enabled {
            return Err(InputReason::NotAdmitted);
        }
        if !self
            .settings
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, &c.settings))
        {
            return Err(InputReason::ForeignSettings);
        }
        if self
            .running_since_us
            .is_some_and(|t| now.saturating_sub(t) > 20000)
        {
            return Err(InputReason::Stale);
        }
        if self.fence.is_none() || self.fence != c.fence || self.source != Some(c.source) {
            return Err(InputReason::OutOfOrder);
        }
        let value = self.analysis.as_ref().ok_or(self.analysis_reason)?;
        let context = AnalysisReadContext {
            settings: c.settings.clone(),
            as_of_us: now,
            sources: self.current_sources.clone(),
            available_bytes: ANALYSIS_TOTAL_BYTES,
        };
        v2_market_analysis::validate_explanation(
            &value.explanation,
            &value.input,
            value.model.as_ref().map(|m| m.manifest()),
            value.opportunity.analysis().and_then(|a| a.inputs.as_ref()),
            &context,
        )?;
        Ok(value.clone())
    }
}
