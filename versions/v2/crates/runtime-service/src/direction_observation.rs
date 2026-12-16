//! Admit observations and advance measurement and Shadow on the same clocks.
use super::*;

impl DirectionOwner {
    /// One accepted market event with the evidence snapshot it produced.
    #[cfg(test)]
    pub(crate) fn observe(
        &mut self,
        event: &MarketEvent,
        market: &MarketStateSnapshot,
        evidence: &EvidenceSnapshot,
    ) {
        self.observe_at(event, market, evidence, event.received_time_us());
    }

    pub(crate) fn observe_at(
        &mut self,
        event: &MarketEvent,
        market: &MarketStateSnapshot,
        evidence: &EvidenceSnapshot,
        received: u64,
    ) {
        let exchange = event.exchange_time_us();
        if self.failed {
            return;
        }
        // Counted before the clocks: a forced close often arrives behind the
        // depth, and the log sums it without moving any clock.
        if let MarketEvent::Liquidation(order) = event {
            self.closes.observed(order);
        }
        // A polled open interest carries the venue's snapshot time, seconds
        // behind the streams: it sets a level and never moves the clock.
        if let MarketEvent::OpenInterest(sample) = event {
            if self.state.note_open_interest(sample) == v2_direction_host::Applied::Duplicate {
                self.counters.duplicate.fetch_add(1, Ordering::Relaxed);
            }
            return;
        }
        // A trade keeps its own venue time: a newer depth frame of another stream
        // in the paired book does not make it late.
        let trade = is_trade(event);
        if (!trade && exchange < market.last_exchange_time_us)
            || received < market.last_receive_time_us
            || received < event.received_time_us()
        {
            self.counters.late.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if self
            .generation
            .is_some_and(|g| g > market.source_generation)
        {
            self.counters.late.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if exchange < self.last_observation_us {
            // Local silence can project a watermark slightly ahead of the returning exchange.
            // A newly received depth stops that projection while event time catches up.
            if let Some((last_exchange, _, last_depth)) = self.clock
                && exchange > last_exchange
                && market.last_receive_time_us > last_depth
                && v2_runtime_core::book_validity_at(
                    market,
                    received,
                    self.settings.intake.book_stale_after_us,
                ) == v2_runtime_core::BookValidity::Valid
            {
                self.clock = Some((exchange, received, market.last_receive_time_us));
            }
            if trade {
                self.observe_trade_behind(event, market, exchange, received);
            } else {
                self.counters.late.fetch_add(1, Ordering::Relaxed);
            }
            return;
        }
        let changed = self
            .generation
            .is_some_and(|g| g < market.source_generation);
        if changed {
            // Reset provider sequence and book-dependent signals. Resolved outcomes stay scoped.
            self.state.interrupt_book();
            self.resting.interrupt();
            if let Some(flow) = &mut self.flow {
                flow.interrupt_generation(exchange);
            }
        }
        self.generation = Some(market.source_generation);
        let valid = v2_runtime_core::book_validity_at(
            market,
            received,
            self.settings.intake.book_stale_after_us,
        );
        match catch_unwind(AssertUnwindSafe(|| {
            self.state.apply_observation(event, market, valid)
        })) {
            Ok(v2_direction_host::Applied::Taken) => {}
            Ok(v2_direction_host::Applied::Duplicate) => {
                self.counters.duplicate.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Ok(v2_direction_host::Applied::Late) => {
                self.counters.late.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Err(_) => {
                self.failed = true;
                self.counters.failures.fetch_add(1, Ordering::Relaxed);
                return;
            }
        }
        self.note_resting(event, market, valid);
        self.clock = Some((exchange, received, market.last_receive_time_us));
        self.last_observation_us = exchange;
        self.keep_warm(exchange);
        if let Some(tally) = self.tally.as_ref().filter(|_| !self.scope_unpublished) {
            tally.event_since(
                exchange.saturating_sub(self.state.age_us(exchange)),
                exchange,
            );
            tally.observation(
                valid == v2_runtime_core::BookValidity::Valid,
                received - market.last_receive_time_us,
            );
        }
        if let Some(flow) = self.flow.as_mut() {
            let price = match event {
                MarketEvent::AggressorTrade(trade) => Some(trade.price),
                _ => None,
            };
            flow.observe_at(market, exchange, received, price);
        }
        let cadence_us = self.settings.direction.ladder.timing_fast_us;
        let now_us = exchange;
        let due = self
            .last_instant_us
            .is_none_or(|last| now_us >= last.saturating_add(cadence_us));
        if !due {
            return;
        }
        self.last_instant_us = Some(now_us);
        let taken = catch_unwind(AssertUnwindSafe(|| {
            (self.measure)(
                market,
                evidence,
                &self.state,
                &self.settings,
                exchange,
                received,
            )
        }));
        let mut record = match taken {
            Ok(Some(record)) => record,
            Ok(None) => return,
            Err(_) => {
                self.failed = true;
                self.counters.failures.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        // The next instant may hold what the slow pieces voted for now.
        self.state.remember_votes(&record);
        let tau_us = self.settings.direction.basis.baseline_us;
        self.state.remember_basis(&record, tau_us);
        self.state.remember_rejection(&record, &self.settings);
        if let Some((_, scope)) = &self.applied {
            record.bind_scope(Arc::clone(scope));
        }
        let evidence = v2_direction_host::evidence_vector(&record);
        let conviction = self.conviction.observe(record.instant_us(), &evidence);
        self.log_evidence(record.instant_us(), record.reference_price(), &evidence);
        let risk = evidence
            .iter()
            .find(|(name, _)| *name == "risk")
            .map(|(_, net)| *net);
        let view = self
            .tally
            .is_some()
            .then(|| crate::flow_status::LiveView::of(&record).with_conviction(conviction.clone()));
        let mut activity = None;
        if let Some(flow) = self.flow.as_mut() {
            flow.decide_at(&Instant::of(&record), conviction, risk, market, received);
            activity = flow.activity();
        }
        if let Some(tally) = self.tally.as_ref().filter(|_| !self.scope_unpublished) {
            tally.call(record.call().word());
            if let Some(view) = view {
                tally.live(view.with_activity(activity));
            }
        }
        let counter = match self.publish.try_send(record) {
            Ok(()) => &self.counters.published,
            Err(_) => &self.counters.dropped,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }
    /// A trade behind the observation clock: the rolling state takes it while its
    /// grid step is open, and a resting order placed before it can fill. The
    /// observation clock, the book age and the measurement cadence stay put.
    fn observe_trade_behind(
        &mut self,
        event: &MarketEvent,
        market: &MarketStateSnapshot,
        exchange: u64,
        received: u64,
    ) {
        let valid = v2_runtime_core::book_validity_at(
            market,
            received,
            self.settings.intake.book_stale_after_us,
        );
        match catch_unwind(AssertUnwindSafe(|| {
            self.state.apply_observation(event, market, valid)
        })) {
            Ok(v2_direction_host::Applied::Taken) => self.note_resting(event, market, valid),
            Ok(v2_direction_host::Applied::Duplicate) => {
                self.counters.duplicate.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Ok(v2_direction_host::Applied::Late) => {
                self.counters.late.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Err(_) => {
                self.failed = true;
                self.counters.failures.fetch_add(1, Ordering::Relaxed);
                return;
            }
        }
        if let (MarketEvent::AggressorTrade(t), Some(flow)) = (event, self.flow.as_mut())
            && valid == v2_runtime_core::BookValidity::Valid
        {
            flow.traded(exchange, t.price);
        }
    }

    /// A spot book level, on the local receive clock: it sets the spot mid and
    /// leaves the venue clock, the book age and the simulation untouched.
    pub(crate) fn observe_spot_quote(&mut self, event: &MarketEvent, market: &MarketStateSnapshot) {
        if self.failed {
            return;
        }
        match catch_unwind(AssertUnwindSafe(|| {
            self.state.apply_observation(event, market, market.validity)
        })) {
            Ok(v2_direction_host::Applied::Duplicate) => {
                self.counters.duplicate.fetch_add(1, Ordering::Relaxed);
            }
            Ok(_) => {}
            Err(_) => {
                self.failed = true;
                self.counters.failures.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Advance only unobservable time when every source is quiet. No price is synthesized.
    pub(crate) fn idle(&mut self, now: u64) {
        let Some((exchange, received, book_time)) = self.clock else {
            return;
        };
        if now.saturating_sub(book_time) <= self.settings.intake.book_stale_after_us {
            return;
        }
        if let Some(tally) = self.tally.as_ref().filter(|_| !self.scope_unpublished) {
            tally.observation(false, now.saturating_sub(book_time));
        }
        let blind = exchange.saturating_add(now.saturating_sub(received));
        if blind > self.last_observation_us {
            self.state.blind_book(blind);
            self.last_observation_us = blind;
            if let Some(flow) = self.flow.as_mut() {
                flow.blind(blind);
            }
        }
    }
}

/// Prints of a venue: each keeps its own time on its own stream.
pub(super) fn is_trade(event: &MarketEvent) -> bool {
    matches!(
        event,
        MarketEvent::AggressorTrade(_) | MarketEvent::Trade(_) | MarketEvent::SpotTrade(_)
    )
}
