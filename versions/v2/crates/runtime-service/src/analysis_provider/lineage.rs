use super::*;
pub(super) fn region(m: &MarketStateSnapshot) -> Option<BookRegion> {
    Some(BookRegion {
        bid_levels: m.bids.len(),
        ask_levels: m.asks.len(),
        farthest_bid: m.bids.last()?.price,
        farthest_ask: m.asks.last()?.price,
    })
}
#[allow(
    clippy::too_many_arguments,
    reason = "copies distinct native source and publication clocks without conflating them"
)]
pub(super) fn stamp(
    owner: InputOwner,
    route: String,
    instrument: String,
    generation: u64,
    sequence: u64,
    event: u64,
    received: u64,
    calculated: u64,
    published: u64,
    revision: u64,
    window: Option<u64>,
    valid: bool,
) -> Arc<SourceStamp> {
    Arc::new(SourceStamp {
        current: SourceWatermark {
            owner,
            instrument,
            route,
            generation,
            sequence,
            valid,
        },
        event_at_us: event,
        received_at_us: received,
        calculated_at_us: calculated,
        published_at_us: published,
        publication_revision: revision,
        window_generation: window,
    })
}
#[derive(Default)]
pub(super) struct ContextLineage {
    pub latest: Option<ContextPublication>,
    boundary: Option<(u64, u64, u64)>,
}
impl ContextLineage {
    pub fn observe(
        &mut self,
        s: &SharedSettingsSnapshot,
        c: &ContextSnapshot,
        m: &MarketStateSnapshot,
        at: u64,
    ) {
        let generation = m.source_generation;
        let index = c.last_sample_index.unwrap_or(0);
        if self
            .boundary
            .is_none_or(|(g, _, last)| g != generation || index <= last)
        {
            self.boundary = Some((generation, c.last_tick_us, index));
        }
        let (_, start, _) = self.boundary.unwrap();
        let window = c
            .last_tick_us
            .checked_sub(start)
            .filter(|age| *age > c.policy.slow_window_us.saturating_add(c.cadence_us))
            .map(|_| generation);
        self.boundary = Some((generation, start, index));
        let source = stamp(
            InputOwner::Context,
            "canonical-context".into(),
            m.symbol.clone(),
            generation,
            m.last_update_id,
            m.last_exchange_time_us,
            m.last_receive_time_us,
            at,
            at,
            index.saturating_add(1),
            window,
            m.validity == BookValidity::Valid,
        );
        self.latest = Some(ContextPublication {
            settings: s.clone(),
            snapshot: Arc::new(c.clone()),
            source: Some(source),
            region: region(m),
        });
    }
}
#[derive(Default)]
pub(super) struct FlowLineage {
    pub last: Option<SourceIdentity>,
    start: Option<u64>,
}
impl FlowLineage {
    pub fn observe(&mut self, value: &AggressorTradeEvent, native: &EvidenceFamilySnapshot) {
        let x = &value.source;
        if native.event_time_us != x.event_time_us || native.receive_time_us != x.receive_time_us {
            return;
        }
        if self.last.as_ref().is_some_and(|p| {
            x.event_time_us < p.event_time_us
                || (x.event_time_us == p.event_time_us && x.sequence <= p.sequence)
        }) {
            return;
        }
        self.start.get_or_insert(x.event_time_us);
        self.last = Some(x.clone());
    }
    pub fn export(
        &self,
        s: &SharedSettingsSnapshot,
        n: &EvidenceSnapshot,
        epoch: u64,
        published: u64,
    ) -> Option<EvidenceLineage> {
        let x = self.last.as_ref()?;
        let f = &n.executed_flow;
        if x.event_time_us != f.event_time_us || x.receive_time_us != f.receive_time_us {
            return None;
        }
        let window = s.operation_profile().policy.fast_window_us;
        let certified = x
            .event_time_us
            .checked_sub(self.start?)
            .filter(|age| *age > window)
            .map(|_| epoch);
        Some(EvidenceLineage {
            current: stamp(
                InputOwner::ExecutedFlow,
                f.source.clone(),
                x.instrument.clone(),
                epoch,
                x.sequence,
                f.event_time_us,
                f.receive_time_us,
                n.generated_at_us,
                published,
                n.revision,
                certified,
                true,
            ),
            previous: None,
            window_us: window,
            region: None,
        })
    }
}
#[derive(Default)]
pub(super) struct PairLineage {
    pub last: Option<(Arc<SourceStamp>, BookRegion)>,
    pub previous: Option<Arc<SourceStamp>>,
    start: Option<(u64, u64)>,
}
impl PairLineage {
    pub fn observe(
        &mut self,
        s: &SharedSettingsSnapshot,
        m: &MarketStateSnapshot,
        n: &EvidenceSnapshot,
    ) {
        let f = &n.liquidity;
        if f.event_time_us != m.last_exchange_time_us || f.receive_time_us != m.last_receive_time_us
        {
            return;
        }
        let Some(region) = region(m) else {
            return;
        };
        let generation = m.source_generation;
        if self.start.is_none_or(|(g, _)| g != generation) {
            self.start = Some((generation, f.event_time_us));
            self.last = None;
            self.previous = None;
        }
        if self
            .last
            .as_ref()
            .is_some_and(|(p, _)| m.last_update_id <= p.current.sequence)
        {
            return;
        }
        self.previous = self.last.as_ref().map(|(p, _)| p.clone());
        self.last = Some((
            stamp(
                InputOwner::Liquidity,
                f.source.clone(),
                m.symbol.clone(),
                generation,
                m.last_update_id,
                f.event_time_us,
                f.receive_time_us,
                n.generated_at_us,
                n.generated_at_us,
                n.revision,
                None,
                m.validity == BookValidity::Valid,
            ),
            region,
        ));
        let _ = s;
    }
    pub fn export(
        &self,
        s: &SharedSettingsSnapshot,
        n: &EvidenceSnapshot,
        published: u64,
    ) -> Option<EvidenceLineage> {
        let (last, region) = self.last.as_ref()?;
        let prev = self.previous.as_ref()?;
        let f = &n.liquidity;
        if last.event_at_us != f.event_time_us
            || last.received_at_us != f.receive_time_us
            || prev.current.generation != last.current.generation
        {
            return None;
        }
        let (generation, start) = self.start?;
        let window = s.operation_profile().policy.fast_window_us;
        let certified = f
            .event_time_us
            .checked_sub(start)
            .filter(|age| *age > window)
            .map(|_| generation);
        Some(EvidenceLineage {
            current: stamp(
                InputOwner::Liquidity,
                f.source.clone(),
                last.current.instrument.clone(),
                generation,
                last.current.sequence,
                f.event_time_us,
                f.receive_time_us,
                n.generated_at_us,
                published,
                n.revision,
                certified,
                last.current.valid,
            ),
            previous: Some(prev.clone()),
            window_us: window,
            region: Some(*region),
        })
    }
}
