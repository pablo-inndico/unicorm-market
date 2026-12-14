use super::{lineage::*, *};
/// Metadata ownership lives in the existing evidence worker. No metric is derived here.
pub struct NativeOwner {
    reader: NativeReader,
    settings: Option<SharedSettingsSnapshot>,
    context: ContextLineage,
    flow: FlowLineage,
    pair: PairLineage,
    epoch: u64,
    acknowledged_loss: u64,
    loss_at_begin: Option<u64>,
    handled_loss: u64,
    handled_overflows: u64,
    source_gap_open: bool,
}
impl NativeOwner {
    pub fn new(reader: NativeReader) -> Self {
        Self {
            reader,
            settings: None,
            context: ContextLineage::default(),
            flow: FlowLineage::default(),
            pair: PairLineage::default(),
            epoch: 1,
            acknowledged_loss: 0,
            loss_at_begin: None,
            handled_loss: 0,
            handled_overflows: 0,
            source_gap_open: false,
        }
    }
    /// Begin before preparation or native mutation. Only this worker writes the token.
    pub fn prepare_loss_scan(&mut self) {
        self.loss_at_begin = self.reader.stable_fence().map(|f| f.loss);
    }
    pub fn begin(&mut self) {
        let _ =
            self.reader
                .shared
                .publication
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                    if n % 2 == 0 {
                        n.checked_add(1)
                    } else {
                        Some(n)
                    }
                });
    }
    /// Called only after pending work/loss retries and the loss FIFO were observed empty.
    pub fn losses_drained(&mut self) {
        if let Some(loss) = self.loss_at_begin {
            if self.reader.shared.loss.load(Ordering::Acquire) == loss
                && self.reader.shared.revoking.load(Ordering::Acquire) == 0
            {
                self.acknowledged_loss = loss;
            }
        }
    }
    fn reset(&mut self) {
        self.context = ContextLineage::default();
        self.flow = FlowLineage::default();
        self.pair = PairLineage::default();
        self.epoch = if self.epoch == 0 {
            0
        } else {
            self.epoch.checked_add(1).unwrap_or(0)
        };
    }
    pub fn invalidate(&mut self) {
        self.epoch = if self.epoch == 0 {
            0
        } else {
            self.epoch.checked_add(1).unwrap_or(0)
        };
        self.clear_raw_lineage();
    }
    fn clear_raw_lineage(&mut self) {
        // Raw-family loss revokes its event lineage, not observed cadence history.
        self.flow = FlowLineage::default();
        self.pair = PairLineage::default();
        if self.reader.token() % 2 == 0 {
            self.begin();
        }
        self.publish(None);
    }
    fn policy(&mut self, s: &SharedSettingsSnapshot) -> bool {
        if !s.candidate().book_analysis.enabled || !NativeReader::supports(s) {
            self.reset();
            self.settings = None;
            return false;
        }
        if self.settings.as_ref().is_some_and(|p| !Arc::ptr_eq(p, s)) {
            self.reset();
        }
        self.settings = Some(s.clone());
        true
    }
    pub fn observe_context(
        &mut self,
        s: &SharedSettingsSnapshot,
        c: &ContextSnapshot,
        m: &MarketStateSnapshot,
        at: u64,
    ) {
        if !self.policy(s) {
            return;
        }
        self.context.observe(s, c, m, at);
    }
    pub fn observe_event(
        &mut self,
        s: &SharedSettingsSnapshot,
        e: &MarketEvent,
        m: &MarketStateSnapshot,
        n: &EvidenceSnapshot,
    ) {
        if !self.policy(s) {
            return;
        }
        match e {
            MarketEvent::AggressorTrade(t) => self.flow.observe(t, &n.executed_flow),
            MarketEvent::Depth(_) | MarketEvent::DepthSnapshot(_) => self.pair.observe(s, m, n),
            _ => {}
        }
    }
    /// Finish after the existing native cache is written. Matching tokens bracket BOTH.
    pub fn finish(&mut self, stage: &MarketEvidenceStage, published: u64, complete: bool) {
        // Legacy callers do not distinguish preparation from unknown source loss.
        self.finish_state(
            stage,
            published,
            complete,
            self.handled_overflows,
            self.handled_overflows,
            !complete,
        );
    }
    /// Keeps native work completion separate from the loss-overflow watermarks.
    pub(crate) fn finish_publication(
        &mut self,
        stage: &MarketEvidenceStage,
        published: u64,
        complete: bool,
        applied_overflows: u64,
        observed_overflows: u64,
    ) {
        self.finish_state(
            stage,
            published,
            complete,
            applied_overflows,
            observed_overflows,
            false,
        );
    }
    fn finish_state(
        &mut self,
        stage: &MarketEvidenceStage,
        published: u64,
        complete: bool,
        applied_overflows: u64,
        observed_overflows: u64,
        unknown_source: bool,
    ) {
        let loss = self.reader.shared.loss.load(Ordering::Acquire);
        let new_loss = loss != self.handled_loss;
        let native_reset = applied_overflows != self.handled_overflows;
        let unresolved = unknown_source
            || applied_overflows != observed_overflows
            || loss != self.acknowledged_loss;
        if new_loss || native_reset || unresolved {
            if new_loss || !self.source_gap_open {
                self.invalidate();
            } else {
                self.clear_raw_lineage();
            }
            self.handled_loss = loss;
            self.handled_overflows = applied_overflows;
            self.source_gap_open = true;
            return;
        }
        self.source_gap_open = false;
        if !complete {
            self.publish(None);
            return;
        }
        let n = stage.snapshot();
        let Some(s) = stage.settings_snapshot() else {
            self.publish(None);
            return;
        };
        if self.epoch == 0
            || !s.candidate().book_analysis.enabled
            || s.requested_allocation_bytes()
                .is_none_or(|b| b + 1024 * 1024 > ANALYSIS_TOTAL_BYTES)
        {
            self.publish(None);
            return;
        }
        if !self.policy(s) {
            self.publish(None);
            return;
        }
        let token = self.reader.token().checked_add(1).unwrap_or(0);
        self.publish(Some(Arc::new(Metadata {
            fence: NativeFence {
                publication: token,
                loss,
            },
            settings: s.clone(),
            context: self.context.latest.clone(),
            executed: (n.executed_flow.quality.loss_count == 0)
                .then(|| self.flow.export(s, n, self.epoch, published))
                .flatten(),
            liquidity: (n.liquidity.quality.loss_count == 0)
                .then(|| self.pair.export(s, n, published))
                .flatten(),
            revision: n.revision,
            calculated_at_us: n.generated_at_us,
            published_at_us: published,
        })));
    }
    fn publish(&mut self, value: Option<Arc<Metadata>>) {
        let token = self.reader.token();
        let Some(next) = token.checked_add(if token % 2 == 1 { 1 } else { 2 }) else {
            return;
        };
        if let Ok(mut target) = self.reader.shared.metadata.try_write() {
            *target = value;
        }
        self.reader
            .shared
            .publication
            .store(next, Ordering::Release);
    }
}

#[cfg(test)]
#[path = "generation_integrity_spec.rs"]
mod generation_integrity_spec;
