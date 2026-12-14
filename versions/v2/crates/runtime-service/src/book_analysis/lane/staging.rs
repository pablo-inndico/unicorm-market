//! A worker-owned draft, not a second cache or scheduler.
use super::*;
pub struct BookPublication {
    pub settings: Option<SharedSettingsSnapshot>,
    pub snapshot: Option<Arc<BookAnalysisSnapshot>>,
    pub status: &'static str,
    pub reason: String,
    pub metrics: BookMetrics,
}
impl BookLane {
    pub fn set_external_reserve(&mut self, bytes: usize) {
        self.external_reserve = bytes;
    }
    /// Release ONLY optional analytical ownership when the combined cap is exhausted.
    pub fn refuse_budget(&mut self) -> BookPublication {
        self.analyzer = None;
        self.last_tick = 0;
        self.last_update = None;
        self.suppressed = None;
        self.draft = None;
        self.metrics.owned_bytes = RESERVE;
        BookPublication {
            settings: None,
            snapshot: None,
            status: "BUDGET",
            reason: "combined book/provider ownership exceeds analysis budget".into(),
            metrics: self.metrics.clone(),
        }
    }

    pub fn tick_staged(&mut self, capture: Capture, now: u64) -> Option<BookPublication> {
        self.deferred = true;
        self.draft = None;
        self.tick(capture, now);
        self.deferred = false;
        self.draft.take()
    }
    pub(super) fn publish(
        &mut self,
        settings: Option<SharedSettingsSnapshot>,
        snapshot: Option<Arc<BookAnalysisSnapshot>>,
        status: &'static str,
        reason: &str,
    ) {
        if self.deferred {
            self.draft = Some(BookPublication {
                settings,
                snapshot,
                status,
                reason: reason.chars().take(256).collect(),
                metrics: self.metrics.clone(),
            });
        } else {
            super::super::cache::publish_book(
                &self.cache,
                settings,
                snapshot,
                status,
                reason,
                &mut self.metrics,
            );
        }
    }
}
