//! Bounded ordering applies only to the post-accept measuring lane.
use super::*;
use std::time::{Duration, Instant as Clock};
use v2_runtime_core::{EventTimeMerge, MergedEvent};

type Context = (MarketStateSnapshot, EvidenceSnapshot);
pub(super) struct Ordered {
    merge: EventTimeMerge<Context>,
    deadline: Option<Clock>,
    hold: Duration,
}

impl Ordered {
    pub(super) fn new(settings: &OperationSnapshot) -> Self {
        let keys = &settings.intake;
        Self {
            merge: EventTimeMerge::with_context(4, keys.merge_max_hold_us, keys.merge_capacity)
                .expect("validated intake bounds"),
            deadline: None,
            hold: Duration::from_micros(keys.merge_max_hold_us),
        }
    }
}

impl DirectionOwner {
    pub(crate) fn queue_event(
        &mut self,
        event: MarketEvent,
        market: MarketStateSnapshot,
        evidence: &EvidenceSnapshot,
        received: Clock,
    ) {
        let Some((applied, _)) = &self.applied else {
            return;
        };
        if event.instrument() != market.symbol
            || market.symbol != applied.pair().as_str()
            || (evidence.source_revision, evidence.source_fingerprint)
                != (applied.revision(), applied.fingerprint())
            || event.source_identity().is_some_and(|s| {
                (s.source_revision, s.source_fingerprint)
                    != (applied.revision(), applied.fingerprint())
            })
        {
            self.reject_foreign();
            return;
        }
        if matches!(event, MarketEvent::SpotBook(_)) {
            // The venue sends no time with a spot quote; the adapter stamps the local
            // receive clock. It can neither order nor age venue-timed events.
            self.observe_spot_quote(&event, &market);
            return;
        }
        let lane = match event {
            MarketEvent::Depth(_) | MarketEvent::DepthSnapshot(_) => 0,
            MarketEvent::Trade(_) | MarketEvent::AggressorTrade(_) => 1,
            MarketEvent::SpotTrade(_) => 2,
            _ => 3,
        };
        self.flush_due();
        self.ordered
            .deadline
            .get_or_insert(received + self.ordered.hold);
        self.ordered
            .merge
            .push_with(lane, event, (market, evidence.clone()));
        while let Some(item) = self.ordered.merge.pop_ready() {
            self.release(item);
        }
        if self.ordered.merge.held() == 0 {
            self.ordered.deadline = None;
        }
    }

    pub(crate) fn wait_for_order(&self) -> Option<Duration> {
        self.ordered
            .deadline
            .map(|at| at.saturating_duration_since(Clock::now()))
    }
    pub(crate) fn flush_due(&mut self) {
        if self.wait_for_order().is_some_and(|d| d.is_zero()) {
            self.flush_order();
        }
    }

    pub(crate) fn flush_order(&mut self) {
        while let Some(item) = self.ordered.merge.pop_oldest() {
            self.release(item);
        }
        self.ordered.deadline = None;
    }

    fn release(&mut self, item: MergedEvent<Context>) {
        // A trade the merge passed keeps its own time; the owner judges it.
        if item.late && !super::observation::is_trade(&item.event) {
            self.counters.late.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let (market, evidence) = item.context;
        // Read local time at release: both the adapter queue and this merge age a book.
        self.observe_at(&item.event, &market, &evidence, (self.now_us)());
    }
}
