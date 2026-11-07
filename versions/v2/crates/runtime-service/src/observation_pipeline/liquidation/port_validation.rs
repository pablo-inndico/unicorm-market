//! Test-only canonical/public-port/async-owner fixture, with real native receipt.
use super::{Disposition, ObservationPipeline, map, spec};
use crate::observation_pipeline::{
    completion::{JoinDisposition, OwnerCompletion},
    ingress::IngressOutcome,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use v2_market_data_binance::{ParsedFuturesEvent, liquidation::LiquidationSide};
use v2_market_observation::liquidation::{
    LiquidationFormulaError, LiquidationOrderSide as Side, observed_snapshot_notional,
};
use v2_market_observation::{
    LimitationCode, ObservationAvailability, ObservationPayload, ObservationSnapshot,
    TypedObservation,
};
use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, MarketApplyOutcome, MarketEvent, SessionRuntime,
    SettingsCandidate, SettingsPort, SharedSettingsSnapshot, SourceIdentity, SourceVenue,
};

pub(crate) struct Fixture {
    pipeline: Option<ObservationPipeline>,
    completion: Option<Arc<OwnerCompletion>>,
    runtime: SessionRuntime,
    pub(crate) settings: SharedSettingsSnapshot,
    cleanup: Arc<AtomicBool>,
    closing: bool,
    closed: Option<(u64, u64)>,
}
impl Fixture {
    pub(crate) fn new() -> Self {
        let port = SettingsPort::new();
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = false;
        c.observation_policy.companion_recording_enabled = false;
        c.observation_policy.executed_trade_bridge = true;
        c.observation_policy.forced_liquidation_bridge = true;
        let settings = port.apply(c).unwrap();
        assert_eq!(
            settings
                .candidate()
                .observation_policy
                .liquidation_queue_capacity,
            128
        );
        assert!(settings.operation_profile().policy.fast_window_us > 62_000_000);
        let runtime = SessionRuntime::new(port, 128);
        assert!(Arc::ptr_eq(
            runtime.applied_settings_snapshot().unwrap(),
            &settings
        ));
        let mut f = Self {
            pipeline: Some(ObservationPipeline::new()),
            completion: None,
            runtime,
            settings,
            cleanup: Arc::new(AtomicBool::new(false)),
            closing: false,
            closed: None,
        };
        spec::ready(f.port(), &f.settings);
        f.completion = Some(f.port().active_completion());
        let plan = f.port().active.read().unwrap();
        assert!(Arc::ptr_eq(&plan.as_ref().unwrap().settings, &f.settings));
        drop(plan);
        f
    }
    fn port(&self) -> &ObservationPipeline {
        self.pipeline.as_ref().expect("open public fixture")
    }
    /// Real canonical preparation is outside measured post-accept handoff.
    pub(crate) fn prepare(&mut self, side: AggressorSide) -> ParsedFuturesEvent {
        let mut input = spec::envelope(&self.settings);
        let Some(Disposition::Available(ref mut details)) = input.liquidation else {
            unreachable!()
        };
        details.side = match side {
            AggressorSide::Buy => LiquidationSide::Buy,
            AggressorSide::Sell => LiquidationSide::Sell,
        };
        let MarketEvent::Liquidation(ref mut event) = input.event else {
            unreachable!()
        };
        event.side = side;
        assert_eq!(self.accept_provider(&input), MarketApplyOutcome::Accepted);
        input
    }
    /// Accept an unchanged external envelope through the same canonical owner.
    pub(crate) fn accept_provider(&mut self, input: &ParsedFuturesEvent) -> MarketApplyOutcome {
        self.runtime.accept_market_input(&input.event).unwrap()
    }
    /// The actual public port, including active-plan/Settings gating.
    pub(crate) fn send(&self, input: &ParsedFuturesEvent) -> IngressOutcome {
        self.port().try_publish_accepted_liquidation(
            &input.event,
            input.liquidation.unwrap(),
            &self.settings,
        )
    }
    /// Expected raw normalization; asynchronous publication must preserve it.
    pub(crate) fn expected(&self, input: &ParsedFuturesEvent) -> TypedObservation {
        map(&input.event, input.liquidation.unwrap(), &self.settings).unwrap()
    }
    pub(crate) fn peer(&mut self) {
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
        assert_eq!(
            self.port()
                .try_publish_accepted_with_companion(&event, None, &self.settings),
            IngressOutcome::Accepted
        );
    }
    pub(crate) fn drain(&self, liquidations: u64, peers: u64) -> Arc<ObservationSnapshot> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(s) = self.port().snapshot() {
                let counts = (s.families[3].observed, s.families[0].observed);
                assert!(
                    counts.0 <= liquidations && counts.1 <= peers,
                    "duplicate public-port publication {counts:?}"
                );
                if counts == (liquidations, peers) {
                    return s;
                }
            }
            assert!(
                Instant::now() < deadline,
                "async public pipeline failed to drain expected counts"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    pub(crate) fn cleanup_receipt(&self) -> Arc<AtomicBool> {
        self.cleanup.clone()
    }
    /// Measure auxiliary Drop separately; only receipt waiting has a2s bound.
    pub(crate) fn finish(&mut self) -> (u64, u64) {
        if let Some(times) = self.closed {
            return times;
        }
        assert!(
            !self.closing,
            "earlier public fixture cleanup did not complete"
        );
        self.closing = true;
        let started = Instant::now();
        drop(self.pipeline.take());
        let drop_us = u64::try_from(started.elapsed().as_micros()).unwrap();
        let waiting = Instant::now();
        let receipt = self
            .completion
            .as_ref()
            .expect("actual active completion retained");
        while !receipt.finished() {
            assert!(
                waiting.elapsed() < Duration::from_secs(2),
                "actual owner receipt did not finish"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let Some(JoinDisposition::Joined(exit)) = receipt.read() else {
            panic!("actual native owner must be Joined")
        };
        assert!(exit.cleanup_complete());
        assert_eq!(exit.result(), Ok(()));
        let wait_us = u64::try_from(waiting.elapsed().as_micros()).unwrap();
        self.closed = Some((drop_us, wait_us));
        self.cleanup.store(true, Ordering::Release);
        (drop_us, wait_us)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let unwinding = std::thread::panicking();
        if let Err(error) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.finish()))
        {
            if unwinding {
                eprintln!("public liquidation fixture cleanup also failed during unwind");
            } else {
                std::panic::resume_unwind(error);
            }
        }
    }
}

/// Validate provider facts and coherent qualified one-snapshot outputs.
pub(crate) fn verify_provider(snapshot: &ObservationSnapshot, expected: TypedObservation) {
    let liq = snapshot.liquidation.unwrap();
    assert!(
        liq.is_valid(),
        "provider snapshot quality contradicts numeric authority"
    );
    let last = liq.latest.unwrap();
    let ObservationPayload::ForcedLiquidationDetails(details) = expected.payload else {
        unreachable!()
    };
    assert_eq!(last.details, details);
    assert_eq!(last.sample, expected.header.sample);
    assert_eq!(last.limitations, expected.header.limitations);
    let source = last.sample.source;
    assert!(source.source_generation > 0);
    assert_eq!(
        (snapshot.settings_revision, snapshot.settings_fingerprint),
        (source.settings_revision, source.settings_fingerprint)
    );
    assert_eq!(
        (liq.settings_revision, liq.settings_fingerprint),
        (source.settings_revision, source.settings_fingerprint)
    );
    assert_eq!(snapshot.families[3].observed, 1);
    assert_eq!(
        (snapshot.families[3].generation, liq.owner_generation),
        (source.source_generation, source.source_generation)
    );
    assert_eq!(snapshot.families[3].last_sequence, 0);
    let v = liq.window;
    assert_eq!(v.source, Some(source));
    assert_eq!(
        v.last_input_receive_time_us,
        Some(last.sample.receive_time_us)
    );
    assert_eq!(v.covered_span_us, 0);
    assert_eq!([v.sides[0].side, v.sides[1].side], [Side::Buy, Side::Sell]);
    assert!(
        v.limitations
            .contains(LimitationCode::PartialProviderCoverage)
    );
    assert!(!matches!(
        v.availability,
        ObservationAvailability::Authoritative | ObservationAvailability::Warming
    ));
    match observed_snapshot_notional(&details, &expected.header) {
        Ok(amount) => {
            assert_eq!(v.retained_samples, 1);
            assert_eq!(v.first_receive_time_us, Some(last.sample.receive_time_us));
            assert_eq!(v.last_receive_time_us, Some(last.sample.receive_time_us));
            for side in v.sides {
                let selected = side.side == details.side;
                assert_eq!(side.samples, usize::from(selected));
                let value = (selected && v.availability == ObservationAvailability::Partial)
                    .then_some(amount);
                assert_eq!(side.notional, value);
                assert_eq!(side.intensity, None);
            }
            if v.availability != ObservationAvailability::Partial {
                assert!(v.limitations.iter().any(|code| !matches!(
                    code,
                    LimitationCode::PartialProviderCoverage
                        | LimitationCode::PayloadIdentityMissing
                )));
            }
        }
        Err(LiquidationFormulaError::ArithmeticOverflow) => {
            assert_eq!(v.retained_samples, 0);
            assert!(v.limitations.contains(LimitationCode::ArithmeticOverflow));
            assert_eq!(v.availability, ObservationAvailability::Unavailable);
            assert!(v.sides.iter().all(|side| side.samples == 0
                && side.notional.is_none()
                && side.intensity.is_none()));
        }
        other => panic!("supported available provider fact failed validation: {other:?}"),
    }
}
