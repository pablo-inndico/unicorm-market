//! Single existing worker, one latest provider input slot and one cache commit.
use super::{cache::*, lane::*};
use crate::analysis_provider::{NativeFence, NativeReader, SOURCE_RESERVE_BYTES};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
use v2_analysis_contracts::*;
#[path = "composition/adaptive.rs"]
mod adaptive;
#[path = "composition/commit.rs"]
mod commit;
type JobKey = (Option<NativeFence>, u64, u64, usize, u64);
type SuppressedJob = (JobKey, &'static str, InputReason);
const SUPPRESSION_BYTES: usize = std::mem::size_of::<Option<SuppressedJob>>();
pub struct CompositionLane {
    models: Option<Arc<v2_market_analysis::ModelRegistry>>,
    model_epoch: u64,
    book: BookLane,
    cache: Arc<Mutex<LaneCache>>,
    reader: NativeReader,
    last: Option<JobKey>,
    suppressed: Option<SuppressedJob>,
    latency: v2_runtime_core::LatencyWindow,
    dispatch_age_us: Option<u64>,
    owned_bytes: usize,
}
impl CompositionLane {
    pub fn new(cache: Arc<Mutex<LaneCache>>, reader: NativeReader) -> Self {
        Self {
            models: None,
            model_epoch: 0,
            book: BookLane::new(cache.clone()),
            cache,
            reader,
            last: None,
            suppressed: None,
            latency: v2_runtime_core::LatencyWindow::new(64),
            dispatch_age_us: None,
            owned_bytes: 0,
        }
    }
    pub fn tick(
        &mut self,
        capture: Capture,
        now: u64,
        current: impl FnOnce() -> Option<CurrentAuthority>,
    ) {
        self.tick_selected(capture, now, current);
    }
    /// Same production dispatch/commit path, with bounded proof fault/timing hooks.
    pub fn tick_with(
        &mut self,
        capture: Capture,
        now: u64,
        work: impl FnOnce(
            Arc<AnalysisInputView>,
            &AnalysisReadContext,
        ) -> Result<Arc<AnalysisComposition>, InputReason>,
        elapsed: impl FnOnce() -> u64,
        current: impl FnOnce() -> Option<CurrentAuthority>,
    ) {
        let input = match &capture {
            Capture::Input(i) => Some(i.clone()),
            _ => None,
        };
        let fence = self.reader.stable_fence();
        let key = input.as_ref().map(|i| {
            (
                fence,
                i.market.source_generation,
                i.market.last_update_id,
                Arc::as_ptr(&i.settings) as usize,
                self.model_epoch,
            )
        });
        if let (Some(book), Some(terminal)) = (&input, self.suppressed) {
            if Some(terminal.0) == key {
                self.replay_failure(book, now, terminal, current());
                return;
            }
        }
        if let Ok(mut c) = self.cache.try_lock() {
            c.running_since_us = None;
            if key.is_some() && self.last == key && c.analysis.is_some() {
                return;
            }
        } else {
            return;
        }
        let retired = if let Ok(mut c) = self.cache.try_lock() {
            c.running_since_us = Some(now);
            c.analysis.take()
        } else {
            return;
        };
        drop(retired);
        self.dispatch_age_us = None;
        let model_reserve = input
            .as_ref()
            .map_or(0, |i| self.model_reserve(&i.settings));
        self.book.set_external_reserve(model_reserve);
        let draft = self.book.tick_staged(capture, now);
        let Some(book) = input else {
            self.last = None;
            self.suppressed = None;
            self.finish(
                draft,
                None,
                None,
                None,
                "DISABLED",
                InputReason::MissingInput,
            );
            return;
        };
        let (mut snapshot, budget, status) = match &draft {
            Some(d) => (
                d.snapshot.clone(),
                ANALYSIS_TOTAL_BYTES
                    .saturating_sub(d.metrics.owned_bytes)
                    .saturating_sub(SOURCE_RESERVE_BYTES + SUPPRESSION_BYTES + model_reserve),
                d.status,
            ),
            None => match self.cache.try_lock() {
                Ok(c) => (
                    c.snapshot.clone(),
                    ANALYSIS_TOTAL_BYTES
                        .saturating_sub(c.metrics.owned_bytes)
                        .saturating_sub(SOURCE_RESERVE_BYTES + SUPPRESSION_BYTES + model_reserve),
                    c.status,
                ),
                Err(_) => return,
            },
        };
        self.owned_bytes = ANALYSIS_TOTAL_BYTES.saturating_sub(budget);
        if budget == 0 {
            let released = self.book.refuse_budget();
            self.owned_bytes = released
                .metrics
                .owned_bytes
                .saturating_add(SOURCE_RESERVE_BYTES + SUPPRESSION_BYTES + model_reserve);
            self.suppressed = key.map(|k| (k, "BUDGET", InputReason::Capacity));
            self.finish(
                Some(released),
                None,
                None,
                None,
                "BUDGET",
                InputReason::Capacity,
            );
            return;
        }
        if status != "ADVISORY" {
            self.finish(
                draft,
                None,
                None,
                None,
                "UNAVAILABLE",
                InputReason::InvalidBook,
            );
            return;
        }
        if !NativeReader::supports(&book.settings) {
            self.finish(draft, None, None, None, "BUDGET", InputReason::Capacity);
            return;
        }
        // A book-specific cadence/suppression cannot prevent a current flow job.
        if snapshot.as_ref().is_some_and(|s| {
            v2_market_analysis::admit_book_publication(
                s,
                &BookReadContext {
                    settings: book.settings.clone(),
                    source: book.market.source_state(),
                    route: book.route.clone(),
                    as_of_us: now,
                },
            )
            .is_err()
        }) {
            snapshot = None;
        }
        let native = self.reader.read(&book.settings, now);
        let (mut input, mut context) = if let Some(n) = native {
            if Some(n.fence) != fence {
                self.finish(
                    draft,
                    None,
                    None,
                    None,
                    "SUPERSEDED",
                    InputReason::OutOfOrder,
                );
                return;
            }
            self.dispatch_age_us = now.checked_sub(n.published_at_us);
            (n.input, n.context)
        } else {
            (
                Arc::new(AnalysisInputView {
                    schema_version: 1,
                    measurement_schema_version:
                        v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
                    settings: book.settings.clone(),
                    assessed_at_us: now,
                    context: None,
                    evidence: None,
                    book: None,
                }),
                AnalysisReadContext {
                    settings: book.settings.clone(),
                    as_of_us: now,
                    sources: Vec::new(),
                    available_bytes: budget,
                },
            )
        };
        Arc::make_mut(&mut input).book = snapshot;
        context.available_bytes = budget;
        for source in &mut context.sources {
            let sampled_context = source.owner == InputOwner::Context
                && input.context.as_ref().is_some_and(|p| p.sampled.is_some());
            if !sampled_context
                && matches!(source.owner, InputOwner::Context | InputOwner::Liquidity)
                && source.generation != book.market.source_generation
            {
                source.generation = book.market.source_generation;
            }
        }
        if let Ok(mut c) = self.cache.try_lock() {
            if let Some((Some(previous), _, _, _, _)) = self.last {
                if let Some(f) = fence {
                    c.coalesced = c.coalesced.saturating_add(
                        (f.publication.saturating_sub(previous.publication) / 2).saturating_sub(1),
                    );
                }
            }
        }
        self.last = key;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            work(input.clone(), &context)
        }));
        let duration = elapsed();
        self.latency.observe(duration);
        let authority = current();
        let valid = authority.as_ref().is_some_and(|a| {
            a.enabled
                && self.model_epoch_current()
                && a.assessed_at_us >= now
                && Arc::ptr_eq(&a.settings, &book.settings)
                && a.source == book.market.source_state()
                && a.fence == fence
                && fence.is_some()
                && self.reader.stable_fence() == fence
        });
        let (result, status, reason) = match result {
            Ok(Ok(v)) if v.requested_bytes > budget => (None, "BUDGET", InputReason::Capacity),
            _ if duration > 20000 => (None, "DEADLINE", InputReason::Stale),
            _ if !valid => (None, "SUPERSEDED", InputReason::OutOfOrder),
            Ok(Ok(v))
                if authority.as_ref().is_some_and(|a| {
                    v.explanation
                        .expires_at_us
                        .is_some_and(|t| a.assessed_at_us > t)
                }) =>
            {
                (None, "STALE", InputReason::Stale)
            }
            Ok(Ok(v)) => (Some(v), "ADVISORY", InputReason::None),
            Ok(Err(e)) => (None, "UNAVAILABLE", e),
            Err(_) => (None, "FAULT", InputReason::WrongModel),
        };
        if let Some(v) = &result {
            self.owned_bytes = self.owned_bytes.saturating_add(v.requested_bytes);
        }
        if result.is_none() {
            self.suppressed = key.map(|k| (k, status, reason));
        } else {
            self.suppressed = None;
        }
        self.finish(
            draft,
            result,
            Some((fence, book.market.source_state())),
            Some(context.sources),
            status,
            reason,
        );
    }
}
