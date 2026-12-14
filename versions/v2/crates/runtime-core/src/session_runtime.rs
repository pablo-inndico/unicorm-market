use crate::runtime_clock::current_time_us;
use crate::session_runtime_event::market_event_identity;
use crate::{
    ContextAggregator, ContextSnapshot, Coordinator, CoordinatorConfig, CoordinatorSnapshot,
    FailureCode, MarketApplyOutcome, MarketEvent, MarketObservationKind, MarketObservationSnapshot,
    MarketRuntime, MarketStateSnapshot, NormalizedEvent, SessionState, SettingsPort,
    SharedSettingsSnapshot,
};

/// Minimal runtime control plane proving that session state does not stop
/// canonical ingestion or open-position supervision.
pub struct SessionRuntime {
    settings: SettingsPort,
    coordinator: Coordinator,
    market: MarketRuntime,
    context: ContextAggregator,
    applied_settings: Option<SharedSettingsSnapshot>,
    latest_market_observation: Option<MarketObservationSnapshot>,
    supervision: SupervisionSnapshot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SupervisionSnapshot {
    pub ticks: u64,
    pub market_events_accepted: u64,
    pub last_tick_us: u64,
}

impl SessionRuntime {
    pub fn market_source_state(&self) -> crate::MarketSourceState {
        self.market.source_state()
    }
    #[must_use]
    pub fn new(settings: SettingsPort, publication_capacity: usize) -> Self {
        let applied_settings = settings.runtime_snapshot();
        Self {
            settings,
            coordinator: Coordinator::new(CoordinatorConfig {
                publication_capacity,
            }),
            market: MarketRuntime::from_settings(applied_settings.clone()),
            context: ContextAggregator::from_settings(applied_settings.clone()),
            applied_settings,
            latest_market_observation: None,
            supervision: SupervisionSnapshot {
                ticks: 0,
                market_events_accepted: 0,
                last_tick_us: 0,
            },
        }
    }

    pub fn accept_market_event(
        &mut self,
        revision: u64,
        received_us: u64,
        canonical_us: u64,
    ) -> Result<(), FailureCode> {
        self.coordinator
            .accept(revision, received_us, canonical_us)?;
        self.supervision.market_events_accepted += 1;
        Ok(())
    }

    pub fn accept_normalized_event(&mut self, event: &NormalizedEvent) -> Result<(), FailureCode> {
        self.coordinator.accept_event(event)?;
        self.supervision.market_events_accepted += 1;
        Ok(())
    }

    pub fn accept_market_input(
        &mut self,
        event: &MarketEvent,
    ) -> Result<MarketApplyOutcome, FailureCode> {
        let outcome = self.market.apply(event);
        if outcome != MarketApplyOutcome::Accepted {
            if matches!(event, MarketEvent::DepthSnapshot(_) | MarketEvent::Depth(_)) {
                self.refresh_market_observation(MarketObservationKind::AuthorityRefresh);
            }
            return Ok(outcome);
        }
        let (event_id, received_us, source_event_us) =
            market_event_identity(event, self.market.revision());
        let revision = self.market.revision();
        let market_snapshot = self.market.snapshot();
        let context = self.context.snapshot();
        let canonical_us = current_time_us()?;
        let normalized = NormalizedEvent::with_source_time(
            event_id.max(1),
            revision,
            source_event_us,
            received_us,
            canonical_us,
            "public-market",
        );
        self.accept_normalized_event(&normalized)?;
        let reference_window_us = context.policy.fast_window_us;
        let visible_depth = market_snapshot.depth.levels();
        self.latest_market_observation = Some(MarketObservationSnapshot {
            kind: MarketObservationKind::Event,
            observed_at_us: received_us,
            source_timestamp_us: source_event_us,
            market: market_snapshot,
            context,
            last_trade_price: self.market.last_trade_price(),
            mark_price: self.market.mark_price(),
            reference_window_us,
            visible_depth,
        });
        Ok(outcome)
    }

    pub fn supervise_open_positions(&mut self) {
        self.supervise_open_positions_at(0);
    }

    pub fn supervise_open_positions_at(&mut self, now_us: u64) {
        self.supervision.ticks += 1;
        self.supervision.last_tick_us = now_us;
    }

    /// Advances regular context time without coupling cadence to event volume.
    pub fn sample_context_at(&mut self, now_us: u64) -> bool {
        let before = self.context.snapshot().last_sample_index;
        let market = self.market.snapshot();
        let context = self
            .context
            .sample_at(now_us, &market, self.market.current_price());
        if context.last_sample_index == before {
            return false;
        }
        self.latest_market_observation = Some(MarketObservationSnapshot {
            kind: MarketObservationKind::Cadence,
            observed_at_us: now_us,
            source_timestamp_us: market.last_exchange_time_us,
            reference_window_us: context.policy.fast_window_us,
            visible_depth: market.depth.levels(),
            market,
            context,
            last_trade_price: self.market.last_trade_price(),
            mark_price: self.market.mark_price(),
        });
        true
    }
    #[must_use]
    pub fn state(&self) -> SessionState {
        self.settings.state()
    }
    #[must_use]
    pub fn supervision(&self) -> SupervisionSnapshot {
        self.supervision
    }
    #[must_use]
    pub fn canonical_revision(&self) -> u64 {
        self.coordinator.snapshot().canonical_revision
    }
    #[must_use]
    pub fn coordinator_snapshot(&self) -> CoordinatorSnapshot {
        self.coordinator.snapshot()
    }

    #[must_use]
    pub fn market_snapshot(&self) -> MarketStateSnapshot {
        self.market.snapshot()
    }

    #[must_use]
    pub fn context_snapshot(&self) -> ContextSnapshot {
        self.context.snapshot()
    }

    #[must_use]
    pub fn market_observation(&self) -> Option<MarketObservationSnapshot> {
        self.latest_market_observation.clone()
    }

    /// Exact immutable Settings snapshot currently owned by runtime consumers.
    #[must_use]
    pub fn applied_settings_snapshot(&self) -> Option<&SharedSettingsSnapshot> {
        self.applied_settings.as_ref()
    }

    /// Complete settings authority retained by canonical market state.
    #[must_use]
    pub fn market_settings_snapshot(&self) -> Option<&SharedSettingsSnapshot> {
        self.market.settings_snapshot()
    }

    /// Complete settings authority retained by context aggregation.
    #[must_use]
    pub fn context_settings_snapshot(&self) -> Option<&SharedSettingsSnapshot> {
        self.context.settings_snapshot()
    }

    /// Atomically projects one accepted snapshot into every currently active
    /// runtime consumer. Settings for future Risk and Execution modules remain
    /// present in the snapshot without pretending those consumers exist yet.
    pub fn apply_settings_snapshot(&mut self, snapshot: SharedSettingsSnapshot) {
        self.market.apply_settings_snapshot(snapshot.clone());
        self.context.apply_settings_snapshot(snapshot.clone());
        self.applied_settings = Some(snapshot);
        self.refresh_market_observation(MarketObservationKind::AuthorityRefresh);
    }

    /// Rebuilds every runtime authority derived from accepted settings.
    /// Market evidence is reset only when symbol or depth changes, while
    /// coordinator counters and supervision remain monotonic.
    pub fn reconfigure_from_settings(&mut self) {
        if let Some(snapshot) = self.settings.runtime_snapshot() {
            self.apply_settings_snapshot(snapshot);
        }
    }

    /// Backward-compatible alias for callers that only changed context policy.
    pub fn reconfigure_context(&mut self) {
        self.reconfigure_from_settings();
    }

    #[must_use]
    pub fn market_events(&self) -> u64 {
        self.market.received_events()
    }

    #[must_use]
    pub fn market_last_event_us(&self) -> u64 {
        self.market.last_event_us()
    }

    pub fn mark_market_stale_at(&mut self, now_us: u64, threshold_us: u64) -> bool {
        let changed = self.market.mark_stale_if(now_us, threshold_us);
        if changed {
            self.refresh_market_observation(MarketObservationKind::AuthorityRefresh);
        }
        changed
    }

    /// Revokes depth authority after an upstream sequence-bearing event is lost.
    /// Recovery requires a complete snapshot from a newer source generation.
    pub fn invalidate_depth_source(&mut self, reason: &str) -> bool {
        let changed = self.market.invalidate_depth_source(reason);
        if changed {
            self.refresh_market_observation(MarketObservationKind::AuthorityRefresh);
        }
        changed
    }

    fn refresh_market_observation(&mut self, kind: MarketObservationKind) {
        let market = self.market.snapshot();
        let context = self.context.snapshot();
        self.latest_market_observation = Some(MarketObservationSnapshot {
            kind,
            observed_at_us: self.market.last_event_us(),
            source_timestamp_us: market.last_exchange_time_us,
            reference_window_us: context.policy.fast_window_us,
            visible_depth: market.depth.levels(),
            market,
            context,
            last_trade_price: self.market.last_trade_price(),
            mark_price: self.market.mark_price(),
        });
    }
}
