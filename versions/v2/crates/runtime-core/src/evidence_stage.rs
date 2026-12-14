use crate::{
    ContextSnapshot, CrossMarketCalculator, DerivativesPressureCalculator, DurationMicros,
    EvidenceAuthority, EvidenceReplayPolicy, EvidenceSnapshot, ExecutedFlowCalculator,
    LiquidityDynamicsCalculator, MarketEvent, MarketStateSnapshot, SharedSettingsSnapshot,
    SourceIdentity, SourceVenue,
    evidence_stage_support::{
        context_family, event_times, evidence_policy_is_unchanged, same_replay_calculation_policy,
    },
};

const DEFAULT_EVIDENCE_WINDOW_US: DurationMicros = 120_000_000;
const DEFAULT_FUTURES_FRESHNESS_US: DurationMicros = 3_000_000;
const DEFAULT_SPOT_FRESHNESS_US: DurationMicros = 3_000_000;
const DEFAULT_INTEREST_FRESHNESS_US: DurationMicros = 15_000_000;
const DEFAULT_LIQUIDATION_FRESHNESS_US: DurationMicros = 5_000_000;
const DEFAULT_MAX_SKEW_US: DurationMicros = 1_000_000;

/// Bounded post-canonical evidence owner, separate from transport and decisions.
pub struct MarketEvidenceStage {
    settings: Option<SharedSettingsSnapshot>,
    flow: ExecutedFlowCalculator,
    liquidity: LiquidityDynamicsCalculator,
    derivatives: DerivativesPressureCalculator,
    cross: CrossMarketCalculator,
    snapshot: EvidenceSnapshot,
    replay_policy: EvidenceReplayPolicy,
    resources: crate::EvidenceResourcePolicy,
    loss_count: u64,
    loss_until_us: u64,
}

impl MarketEvidenceStage {
    #[must_use]
    pub fn from_settings(settings: Option<SharedSettingsSnapshot>) -> Self {
        Self::with_resources(settings, crate::EvidenceResourcePolicy::LegacyV1)
    }

    /// Rebuilds the bounded evidence calculators from persisted immutable
    /// policy. This is the only constructor used by semantic dataset replay.
    #[must_use]
    pub fn from_replay_policy(replay_policy: EvidenceReplayPolicy) -> Self {
        Self::new(None, replay_policy, crate::EvidenceResourcePolicy::LegacyV1)
    }

    fn new(
        settings: Option<SharedSettingsSnapshot>,
        replay_policy: EvidenceReplayPolicy,
        resources: crate::EvidenceResourcePolicy,
    ) -> Self {
        let mut snapshot = EvidenceSnapshot::unavailable();
        snapshot.source_revision = replay_policy.source_revision;
        snapshot.source_fingerprint = replay_policy.source_fingerprint;
        snapshot.evidence_set_version = replay_policy.evidence_set_version.clone();
        Self {
            settings,
            resources,
            flow: ExecutedFlowCalculator::with_resource_policy(replay_policy.window_us, resources),
            liquidity: LiquidityDynamicsCalculator::with_window(
                crate::CANONICAL_BOOK_LEVELS,
                replay_policy.window_us,
            ),
            derivatives: DerivativesPressureCalculator::new(4_096, replay_policy.window_us),
            cross: CrossMarketCalculator::new(replay_policy.max_cross_source_skew_us),
            snapshot,
            replay_policy,
            loss_count: 0,
            loss_until_us: 0,
        }
    }

    #[must_use]
    pub fn settings_snapshot(&self) -> Option<&SharedSettingsSnapshot> {
        self.settings.as_ref()
    }

    #[must_use]
    pub fn replay_policy(&self) -> &EvidenceReplayPolicy {
        &self.replay_policy
    }

    pub fn apply_settings_snapshot(&mut self, settings: SharedSettingsSnapshot) {
        if self
            .settings
            .as_ref()
            .is_some_and(|current| evidence_policy_is_unchanged(current, &settings))
        {
            self.replay_policy.source_revision = settings.revision();
            self.replay_policy.source_fingerprint = settings.fingerprint();
            self.replay_policy.evidence_set_version =
                settings.candidate().evidence_set_version.clone();
            self.snapshot.source_revision = settings.revision();
            self.snapshot.source_fingerprint = settings.fingerprint();
            self.snapshot.evidence_set_version = settings.candidate().evidence_set_version.clone();
            self.settings = Some(settings);
            return;
        }
        *self = Self::with_resources(Some(settings), self.resources);
    }

    /// Applies persisted replay policy provenance without resetting calculators
    /// when the calculation policy itself is unchanged.
    pub fn apply_replay_policy(&mut self, policy: EvidenceReplayPolicy) {
        self.apply_replay_envelope(crate::EvidenceReplayEnvelope {
            calculation: policy,
            resources: crate::EvidenceResourcePolicy::LegacyV1,
        });
    }

    /// Invalidates the affected evidence window after an upstream or bounded
    /// handoff loss. Calculators restart from causal post-loss observations.
    pub fn observe_loss(&mut self, observed_at_us: u64, count: u64) {
        if count == 0 {
            return;
        }
        let accumulated = if observed_at_us <= self.loss_until_us {
            self.loss_count.saturating_add(count)
        } else {
            count
        };
        let revision = self.snapshot.revision;
        let settings = self.settings.clone();
        *self = if self.resources == crate::EvidenceResourcePolicy::LegacyV1 {
            Self::from_settings(settings)
        } else {
            Self::new(settings, self.replay_policy.clone(), self.resources)
        };
        self.snapshot.revision = revision;
        self.snapshot.generated_at_us = observed_at_us;
        self.loss_count = accumulated;
        self.loss_until_us = observed_at_us.saturating_add(self.replay_policy.window_us);
        apply_loss_to_snapshot(&mut self.snapshot, accumulated);
    }

    pub fn apply(
        &mut self,
        event: &MarketEvent,
        market: &MarketStateSnapshot,
        context: &ContextSnapshot,
    ) {
        let (revision, fingerprint) = self.source_provenance();
        let (event_time_us, receive_time_us) = event_times(event);
        match event {
            MarketEvent::AggressorTrade(value) => {
                self.flow.observe(value);
                self.cross
                    .observe_futures(value.price, value.source.clone());
            }
            MarketEvent::Trade(value) => {
                self.cross.observe_futures(
                    value.price,
                    SourceIdentity {
                        venue: SourceVenue::FuturesPerpetual,
                        instrument: value.symbol.clone(),
                        sequence: value.trade_id,
                        event_time_us: value.exchange_time_us,
                        receive_time_us: value.received_time_us,
                        source_revision: revision,
                        source_fingerprint: fingerprint,
                    },
                );
            }
            MarketEvent::Depth(_) | MarketEvent::DepthSnapshot(_) => {
                self.liquidity.observe(
                    market,
                    event_time_us,
                    receive_time_us,
                    revision,
                    fingerprint,
                );
            }
            MarketEvent::ReferencePrice(value) => self.derivatives.observe_reference(value),
            MarketEvent::OpenInterest(value) => self.derivatives.observe_open_interest(value),
            MarketEvent::Liquidation(value) => self.derivatives.observe_liquidation(value),
            MarketEvent::SpotTrade(value) => {
                self.cross.observe_spot(value.price, value.source.clone())
            }
            MarketEvent::SpotBook(value) => self.cross.observe_spot(
                (value.best_bid + value.best_ask) / 2.0,
                value.source.clone(),
            ),
            MarketEvent::MarkPrice(_) => {}
        }
        self.publish(receive_time_us, context);
    }

    /// Re-evaluates time-driven evidence from the latest cadence snapshot.
    /// This does not invent a market event and is used by live cadence ticks
    /// and semantic replay alike.
    pub fn refresh_context(&mut self, observed_at_us: u64, context: &ContextSnapshot) {
        self.publish(observed_at_us, context);
    }

    #[must_use]
    pub fn snapshot(&self) -> &EvidenceSnapshot {
        &self.snapshot
    }

    fn source_provenance(&self) -> (u64, u64) {
        (
            self.replay_policy.source_revision,
            self.replay_policy.source_fingerprint,
        )
    }

    fn publish(&mut self, now_us: u64, context: &ContextSnapshot) {
        if now_us >= self.loss_until_us {
            self.loss_count = 0;
        }
        let (derivatives, forced_flow) = self.derivatives.snapshot(
            now_us,
            self.replay_policy.futures_freshness_us,
            self.replay_policy.interest_freshness_us,
            self.replay_policy.liquidation_freshness_us,
        );
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.snapshot.generated_at_us = now_us;
        self.snapshot.executed_flow = self
            .flow
            .snapshot(now_us, self.replay_policy.futures_freshness_us);
        self.snapshot.liquidity = self
            .liquidity
            .snapshot(now_us, self.replay_policy.futures_freshness_us);
        self.snapshot.derivatives = derivatives;
        self.snapshot.forced_flow = forced_flow;
        self.snapshot.spot_perpetual = self.cross.snapshot(
            now_us,
            self.replay_policy
                .futures_freshness_us
                .max(self.replay_policy.spot_freshness_us),
        );
        self.snapshot.volatility_activity =
            context_family(now_us, context, self.replay_policy.futures_freshness_us);
        if self.loss_count > 0 {
            apply_loss_to_snapshot(&mut self.snapshot, self.loss_count);
        }
    }
}

fn apply_loss_to_snapshot(snapshot: &mut EvidenceSnapshot, count: u64) {
    for family in [
        &mut snapshot.executed_flow,
        &mut snapshot.liquidity,
        &mut snapshot.derivatives,
        &mut snapshot.forced_flow,
        &mut snapshot.spot_perpetual,
        &mut snapshot.volatility_activity,
    ] {
        family.quality.loss_count = count;
        family.quality.sequence_continuous = false;
        family.authority = EvidenceAuthority::Unavailable;
        family.limitation = format!(
            "{}; {count} upstream or handoff losses affect this evidence window",
            family.limitation
        );
    }
}

mod resources;
