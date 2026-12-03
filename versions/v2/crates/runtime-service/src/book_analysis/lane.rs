//! Bounded off-path ownership. No canonical callback, persistence or TUI wait.
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
use v2_analysis_contracts::{operator_book::BookMetrics, *};
use v2_market_analysis::BookAnalyzer;
use v2_runtime_core::{LatencyWindow, SharedSettingsSnapshot};
pub const MEMORY_LIMIT: usize = 8 * 1024 * 1024;
// Worker stack/native reserve, one bounded external response and temporary DTOs.
const RESERVE: usize = 512 * 1024 + 2 * 65536 + 64 * 1024;
pub enum Capture {
    Input(BookInput),
    Disabled,
    Unavailable(Option<SharedSettingsSnapshot>, String),
}
pub struct LaneCache {
    pub settings: Option<SharedSettingsSnapshot>,
    pub snapshot: Option<Arc<BookAnalysisSnapshot>>,
    pub status: &'static str,
    pub reason: String,
    pub metrics: BookMetrics,
}
impl Default for LaneCache {
    fn default() -> Self {
        Self {
            settings: None,
            snapshot: None,
            status: "DISABLED",
            reason: "analysis has not been enabled".into(),
            metrics: BookMetrics::default(),
        }
    }
}
pub struct BookLane {
    cache: Arc<Mutex<LaneCache>>,
    analyzer: Option<BookAnalyzer>,
    latency: LatencyWindow,
    last_tick: u64,
    last_update: Option<(u64, u64)>,
    suppressed: Option<(String, u64, u64)>,
    metrics: BookMetrics,
}
impl BookLane {
    pub fn new(cache: Arc<Mutex<LaneCache>>) -> Self {
        Self {
            cache,
            analyzer: None,
            latency: LatencyWindow::new(64),
            last_tick: 0,
            last_update: None,
            suppressed: None,
            metrics: BookMetrics::default(),
        }
    }
    pub fn tick(&mut self, capture: Capture, now: u64) {
        let start = Instant::now();
        self.tick_with(
            capture,
            now,
            |a, i, t| a.assess(i, t),
            || start.elapsed().as_micros().try_into().unwrap_or(u64::MAX),
        );
    }
    /// Injection seam executes the exact production transition for finite fault proof.
    pub fn tick_with(
        &mut self,
        capture: Capture,
        now: u64,
        work: impl FnOnce(
            &mut BookAnalyzer,
            &BookInput,
            u64,
        ) -> Result<Arc<BookAnalysisSnapshot>, AnalysisError>,
        elapsed: impl FnOnce() -> u64,
    ) {
        let input = match capture {
            Capture::Input(i) => i,
            Capture::Disabled => {
                self.analyzer = None;
                self.last_tick = 0;
                self.metrics.owned_bytes = RESERVE;
                self.publish(None, None, "DISABLED", "disabled by applied Settings");
                return;
            }
            Capture::Unavailable(s, reason) => {
                if self
                    .analyzer
                    .as_ref()
                    .is_some_and(|a| s.as_ref().is_none_or(|s| !Arc::ptr_eq(a.settings(), s)))
                {
                    self.analyzer = None;
                }
                if let Some(a) = self.analyzer.as_mut() {
                    a.invalidate();
                }
                self.last_tick = 0;
                let owned = self
                    .analyzer
                    .as_ref()
                    .and_then(|a| a.requested_owned_bytes())
                    .unwrap_or(0)
                    .saturating_add(
                        s.as_ref()
                            .and_then(|s| s.requested_allocation_bytes())
                            .unwrap_or(0),
                    )
                    .saturating_add(RESERVE);
                self.metrics.owned_bytes = owned;
                if owned > MEMORY_LIMIT {
                    self.analyzer = None;
                    self.publish(None, None, "BUDGET", "settings retention exceeds budget");
                } else {
                    self.publish(s, None, "UNAVAILABLE", &reason);
                }
                return;
            }
        };
        let settings = input.settings.clone();
        if settings
            .requested_allocation_bytes()
            .is_none_or(|n| n.saturating_add(RESERVE) > MEMORY_LIMIT)
        {
            self.analyzer = None;
            self.publish(
                None,
                None,
                "BUDGET",
                "complete Settings exceeds analysis budget",
            );
            return;
        }
        let changed = self
            .analyzer
            .as_ref()
            .is_none_or(|a| !Arc::ptr_eq(a.settings(), &settings));
        // Never wait for an observer or overlap two different full Settings allocations.
        match self.cache.try_lock() {
            Ok(mut cache) => {
                if changed {
                    cache.snapshot = None;
                    cache.settings = Some(settings.clone());
                    cache.status = "WARMING";
                    cache.reason = "applied settings changed".into();
                }
            }
            Err(_) => {
                self.metrics.publication_skips += 1;
                return;
            }
        }
        if changed {
            self.analyzer = Some(BookAnalyzer::new(settings.clone()));
            self.last_tick = 0;
            self.last_update = None;
            self.suppressed = None;
        }
        if self.suppressed.as_ref().is_some_and(|(r, g, q)| {
            r == &input.route
                && *g == input.market.source_generation
                && *q == input.market.last_update_id
        }) {
            return;
        }
        let cadence = settings.candidate().book_analysis.sample_cadence_us;
        if self.last_tick != 0
            && now
                .checked_sub(self.last_tick)
                .is_none_or(|age| age < cadence)
        {
            return;
        }
        self.last_tick = now;
        if let Some((g, count)) = self.last_update {
            if g == input.market.source_generation {
                self.metrics.replacements = self.metrics.replacements.saturating_add(
                    input
                        .market
                        .update_count
                        .saturating_sub(count.saturating_add(1)),
                );
            }
        }
        self.last_update = Some((input.market.source_generation, input.market.update_count));
        let owner = self.analyzer.as_mut().unwrap();
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(owner, &input, now)));
        let duration = elapsed();
        self.latency.observe(duration);
        let d = self.latency.distribution();
        self.metrics.samples = d.count;
        self.metrics.current_us = d.current_us;
        self.metrics.p50_us = d.p50_us;
        self.metrics.p95_us = d.p95_us;
        self.metrics.p99_us = d.p99_us;
        self.metrics.max_us = d.max_us;
        self.metrics.readiness = d.readiness.as_str().into();
        let retained = owner.requested_owned_bytes().unwrap_or(usize::MAX);
        let old = self
            .cache
            .try_lock()
            .ok()
            .and_then(|c| c.snapshot.as_ref().map(|s| s.requested_owned_bytes()))
            .unwrap_or(65536);
        self.metrics.owned_bytes = retained
            .saturating_add(old)
            .saturating_add(market_lease_bytes(&input.market))
            .saturating_add(RESERVE);
        if self.metrics.owned_bytes > MEMORY_LIMIT {
            // Resource containment wins over timing, including simultaneous failures.
            self.analyzer = None;
            self.suppressed = None;
            self.publish(None, None, "BUDGET", "ownership budget exceeded");
            return;
        }
        if duration > 20000 {
            // Only completed/duplicate causal work may preserve temporal state.
            if !matches!(
                &result,
                Ok(Ok(_)) | Ok(Err(AnalysisError::Duplicate | AnalysisError::BeforeCadence))
            ) {
                owner.invalidate();
            }
            // Completed causal samples remain known, but this late revision must never publish.
            self.suppressed = Some((
                input.route.clone(),
                input.market.source_generation,
                input.market.last_update_id,
            ));
            self.metrics.deadline_misses += 1;
            self.publish(
                Some(settings),
                None,
                "DEADLINE",
                "analysis deadline exceeded; upstream continues",
            );
            return;
        }
        match result {
            Ok(Ok(snapshot)) => self.publish(
                Some(settings),
                Some(snapshot),
                "ADVISORY",
                "descriptive book analysis; prediction NOT ADMITTED",
            ),
            Ok(Err(AnalysisError::Duplicate | AnalysisError::BeforeCadence)) => {
                let latest = owner.latest_at(now).cloned();
                self.publish(
                    Some(settings),
                    latest,
                    "ADVISORY",
                    "no newer eligible book sample",
                );
            }
            Ok(Err(error)) => {
                owner.invalidate();
                self.publish(
                    Some(settings),
                    None,
                    "UNAVAILABLE",
                    &format!("input rejected: {error:?}"),
                );
            }
            Err(_) => {
                owner.invalidate();
                self.publish(
                    Some(settings),
                    None,
                    "FAULT",
                    "analysis panicked; upstream continues",
                );
            }
        }
    }
    fn publish(
        &mut self,
        settings: Option<SharedSettingsSnapshot>,
        snapshot: Option<Arc<BookAnalysisSnapshot>>,
        status: &'static str,
        reason: &str,
    ) {
        if let Ok(mut cache) = self.cache.try_lock() {
            *cache = LaneCache {
                settings,
                snapshot,
                status,
                reason: reason.chars().take(256).collect(),
                metrics: self.metrics.clone(),
            };
        } else {
            self.metrics.publication_skips = self.metrics.publication_skips.saturating_add(1);
        }
    }
}
