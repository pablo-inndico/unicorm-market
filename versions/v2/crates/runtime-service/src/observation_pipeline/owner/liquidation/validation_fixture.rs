//! Actual canonical admission, owner unit and paired cache; no archive recovery.
use super::*;
use crate::observation_pipeline::{
    ingress::{IngressOutcome, ObservationIngress},
    liquidation::admit_to,
    mapper,
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    owner_context::ObservationOwnerContext,
    status::ObservationCache,
};
use std::sync::{RwLock, atomic::AtomicBool};
use v2_market_data_binance::{
    AdapterPairIdentity, AggregateTradeCompanionDisposition, FuturesMarketFamily,
    ParsedFuturesEvent, liquidation::*,
};
use v2_market_observation::ObservationSnapshot;
use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, LiquidationEvent, MarketApplyOutcome, MarketEvent,
    SessionRuntime, SettingsCandidate, SettingsPort, SharedSettingsSnapshot, SourceIdentity,
    SourceVenue,
};

#[path = "validation_spec.rs"]
mod spec;
#[cfg(unix)]
#[path = "validation_access.rs"]
mod validation_access;

pub(crate) struct Fixture {
    owner: Option<OwnerState>,
    history: Option<Arc<OpenInterestHistorySupervisor>>,
    runtime: SessionRuntime,
    settings: SharedSettingsSnapshot,
    cleanup_complete: Arc<AtomicBool>,
    cleanup_started: bool,
}

fn settings() -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.enabled = false;
    candidate.observation_policy.companion_recording_enabled = false;
    candidate.observation_policy.forced_liquidation_bridge = true;
    candidate.observation_policy.executed_trade_bridge = true;
    assert_eq!(candidate.observation_policy.liquidation_queue_capacity, 128);
    SettingsPort::new().apply(candidate).unwrap()
}

impl Fixture {
    fn new(settings: SharedSettingsSnapshot) -> Self {
        assert!(!settings.candidate().dataset_policy.enabled);
        assert!(
            !settings
                .candidate()
                .observation_policy
                .companion_recording_enabled
        );
        let mut runtime = SessionRuntime::new(SettingsPort::new(), 128);
        runtime.apply_settings_snapshot(settings.clone());
        assert!(Arc::ptr_eq(
            runtime.applied_settings_snapshot().unwrap(),
            &settings
        ));
        let authority = CaptureBindingAuthority::default();
        let (ingress, receiver) =
            ObservationIngress::bounded_linked(settings.clone(), None, authority.clone());
        let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
            4,
            authority.clone(),
            ingress.publication_gate(),
        );
        let history = Arc::new(OpenInterestHistorySupervisor::start().unwrap());
        let context = ObservationOwnerContext {
            recording_root: None,
            base_recorder_status: None,
            current_open_interest_status: Arc::new(RwLock::new(None)),
            history_supervisor: history.clone(),
            audit_ingress: audit,
            audit_receiver,
            capture_authority: authority,
        };
        let owner = OwnerState::new(
            receiver,
            ingress,
            settings.clone(),
            ObservationCache::new().begin_activation(1),
            Arc::new(AtomicBool::new(true)),
            context,
        );
        assert!(Arc::ptr_eq(&owner.settings, &settings));
        Self {
            owner: Some(owner),
            history: Some(history),
            runtime,
            settings,
            cleanup_complete: Arc::new(AtomicBool::new(false)),
            cleanup_started: false,
        }
    }

    fn state(&self) -> &OwnerState {
        self.owner.as_ref().expect("open fixture")
    }
    fn state_mut(&mut self) -> &mut OwnerState {
        self.owner.as_mut().expect("open fixture")
    }
    fn envelope(&self, side: AggressorSide, average_price: f64) -> ParsedFuturesEvent {
        let received = crate::now_us();
        let value = LiquidationCompanion {
            route: v2_market_data_binance::FuturesStreamRoute::Market,
            symbol: LiquidationSymbol::new(self.settings.pair().as_str()).unwrap(),
            pair: AdapterPairIdentity::new(self.settings.pair().as_str()).unwrap(),
            market_family: FuturesMarketFamily::UsdM,
            quantity_unit: LiquidationQuantityUnit::BaseAsset,
            payload_identity_missing: true,
            side: match side {
                AggressorSide::Buy => LiquidationSide::Buy,
                AggressorSide::Sell => LiquidationSide::Sell,
            },
            status: LiquidationStatus::PartiallyFilled,
            order_price: 100.0,
            average_price,
            original_quantity: 3.0,
            last_filled_quantity: 0.25,
            filled_quantity: 1.0,
            event_time_us: received - 1,
            trade_time_us: received - 2,
            receive_time_us: received,
            source_generation: 3,
            source_revision: self.settings.revision(),
            source_fingerprint: self.settings.fingerprint(),
        };
        ParsedFuturesEvent {
            source_time: None,
            mark: None,
            event: MarketEvent::Liquidation(LiquidationEvent {
                source: SourceIdentity {
                    venue: SourceVenue::FuturesPerpetual,
                    instrument: self.settings.pair().as_str().into(),
                    sequence: value.trade_time_us,
                    event_time_us: value.trade_time_us,
                    receive_time_us: received,
                    source_revision: value.source_revision,
                    source_fingerprint: value.source_fingerprint,
                },
                side,
                price: value.order_price,
                original_quantity: value.original_quantity,
                filled_quantity: value.filled_quantity,
                partial_coverage: true,
            }),
            companion: AggregateTradeCompanionDisposition::NotApplicable,
            liquidation: Some(LiquidationCompanionDisposition::Available(value)),
        }
    }
    fn admit(&mut self, input: &ParsedFuturesEvent) -> IngressOutcome {
        assert_eq!(
            self.runtime.accept_market_input(&input.event).unwrap(),
            MarketApplyOutcome::Accepted,
            "fixture handoff requires actual canonical acceptance"
        );
        admit_to(
            &self.state().ingress,
            &input.event,
            input.liquidation.expect("liquidation adapter disposition"),
            &self.settings,
        )
    }
    fn peer(&mut self) {
        let now = crate::now_us();
        let event = MarketEvent::AggressorTrade(AggressorTradeEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: self.settings.pair().as_str().into(),
                sequence: self.runtime.canonical_revision() + 1,
                event_time_us: now,
                receive_time_us: now,
                source_revision: self.settings.revision(),
                source_fingerprint: self.settings.fingerprint(),
            },
            side: AggressorSide::Buy,
            price: 100.0,
            quantity: 1.0,
        });
        assert_eq!(
            self.runtime.accept_market_input(&event).unwrap(),
            MarketApplyOutcome::Accepted
        );
        let item = mapper::map_accepted_event(&event, &self.settings).unwrap();
        assert!(Arc::ptr_eq(&item.settings, &self.settings));
        assert_eq!(
            self.state().ingress.try_publish(item),
            IngressOutcome::Accepted
        );
    }
    fn consume(&mut self) {
        let state = self.state_mut();
        state.current = state.receiver.try_next();
        assert!(
            state.current.is_some(),
            "actual receiver must contain accepted work"
        );
        assert!(Arc::ptr_eq(
            &state.current.as_ref().unwrap().settings,
            &state.settings
        ));
        assert!(state.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
    }
    fn publish(&mut self) -> Arc<ObservationSnapshot> {
        self.state_mut().publish();
        assert!(!self.state().dirty, "uncontended paired publication");
        self.state()
            .cache
            .try_snapshot()
            .expect("actual owner publication")
    }
    fn close(&mut self) {
        if self.cleanup_complete.load(Ordering::Acquire) {
            return;
        }
        assert!(
            !self.cleanup_started,
            "previous fixture cleanup did not complete"
        );
        self.cleanup_started = true;
        if let Some(mut state) = self.owner.take() {
            super::super::shutdown_spec::shutdown(&mut state);
            assert_eq!(state.child_result.as_ref(), Some(&Ok(())));
            assert!(
                state.recorder.recorder.is_none(),
                "recording OFF has no native recorder"
            );
            drop(state);
        }
        if let Some(history) = self.history.take() {
            assert_eq!(
                Arc::strong_count(&history),
                1,
                "owner must release idle history alias"
            );
            // Existing Drop synchronously stops and joins the idle supervisor.
            drop(
                Arc::try_unwrap(history)
                    .ok()
                    .expect("exclusive idle history owner"),
            );
        }
        self.cleanup_complete.store(true, Ordering::Release);
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let already_panicking = std::thread::panicking();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.close()));
        // If shutdown asserted, state was already taken and unwound; release the
        // remaining idle history owner before preserving the original failure.
        drop(self.history.take());
        if let Err(error) = result {
            if already_panicking {
                eprintln!("liquidation validation fixture cleanup also failed during unwind");
            } else {
                std::panic::resume_unwind(error);
            }
        }
    }
}
