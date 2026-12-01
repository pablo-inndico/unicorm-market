use super::*;
use crate::{
    RuntimeState, evidence_pipeline::EvidencePipeline, operator_projection::OperatorProjection,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use v2_market_data_binance::{
    AdapterConfig, AdapterPairIdentity, MarkPriceCompanion, MarkPriceFrame, MarkPriceFrameKind,
};
use v2_market_observation::{ObservationFamily, ObservationSnapshot};
use v2_runtime_core::{
    FileSettingsRepository, SessionRuntime, SettingsCandidate, SettingsPort, SharedSettingsSnapshot,
};

pub(crate) struct Fixture {
    pub(crate) settings: SharedSettingsSnapshot,
    pub(crate) state: Arc<Mutex<RuntimeState>>,
    pub(crate) pipeline: super::super::ObservationPipeline,
    pub(crate) projection: OperatorProjection,
    pub(crate) evidence: EvidencePipeline,
}
impl Fixture {
    pub(crate) fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = false;
        c.observation_policy.companion_recording_enabled = false;
        c.observation_policy.reference_price_bridge = true;
        c.observation_policy.current_open_interest_bridge = true;
        let port = SettingsPort::new();
        let settings = port.apply(c).unwrap();
        Self::from_settings(port, settings)
    }
    pub(crate) fn from_settings(port: SettingsPort, settings: SharedSettingsSnapshot) -> Self {
        let mut runtime = SessionRuntime::new(port.clone(), 8);
        runtime.apply_settings_snapshot(settings.clone());
        assert!(Arc::ptr_eq(
            runtime.applied_settings_snapshot().unwrap(),
            &settings
        ));
        let state = Arc::new(Mutex::new(RuntimeState {
            settings: port,
            staged: settings.candidate().clone(),
            runtime,
            repository: FileSettingsRepository::new(
                std::env::temp_dir().join("unwritten-mark-transport-settings"),
            ),
            status: "mark transport fixture".into(),
            market_status: None,
            futures_market_status: None,
            spot_status: None,
            open_interest_status: None,
            market_enabled: true,
        }));
        let pipeline = super::super::ObservationPipeline::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while !pipeline.apply_settings(settings.clone())
            || !pipeline.ordinary_ready_for_test(&settings)
        {
            assert!(
                Instant::now() < deadline,
                "ordinary mark fixture activation"
            );
            std::thread::yield_now();
        }
        Self {
            settings,
            state,
            pipeline,
            projection: OperatorProjection::start(),
            evidence: EvidencePipeline::start(8),
        }
    }
    pub(crate) fn send(&self, envelope: ParsedFuturesEvent) {
        crate::workers_market::accept_polled_futures_event(
            &self.state,
            &self.projection,
            &self.evidence,
            Some(envelope),
            &self.pipeline,
        );
    }
    pub(crate) fn ingress_status(&self) -> super::super::ingress::FamilyIngressSnapshot {
        let active = self.pipeline.active.read().unwrap();
        *active
            .as_ref()
            .unwrap()
            .active
            .as_ref()
            .unwrap()
            .ingress
            .snapshot()
            .family(ObservationFamily::ReferencePrice)
            .unwrap()
    }
    pub(crate) fn ingress_generation(&self) -> u64 {
        self.ingress_status().generation
    }
    pub(crate) fn wait_mark(&self, receive_time: u64) -> Arc<ObservationSnapshot> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(s) = self.pipeline.snapshot()
                && s.reference
                    .as_ref()
                    .and_then(|r| r.mark)
                    .is_some_and(|m| m.fact.identity.receive_time_us >= receive_time)
            {
                return s;
            }
            assert!(
                Instant::now() < deadline,
                "actual mark owner did not publish the admitted frame"
            );
            std::thread::yield_now();
        }
    }
    pub(crate) fn revision(&self) -> u64 {
        self.state.lock().unwrap().runtime.canonical_revision()
    }
    pub(crate) fn current(&self) {
        assert_eq!(
            self.pipeline.advance_current_open_interest_generation(),
            Some(1)
        );
        use v2_runtime_core::{OpenInterestSample, SourceIdentity, SourceVenue};
        let time = crate::now_us();
        let event = MarketEvent::OpenInterest(OpenInterestSample {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".into(),
                sequence: 1,
                event_time_us: time,
                receive_time_us: time,
                source_revision: self.settings.revision(),
                source_fingerprint: self.settings.fingerprint(),
            },
            open_interest_base: 2.0,
            requested_cadence_us: self.settings.candidate().open_interest_poll_us,
            observed_cadence_us: None,
            rate_limited: false,
        });
        let source = crate::market_worker_open_interest::slot::start_source(
            self.settings.clone(),
            || Ok(()),
            || Some(1),
        )
        .unwrap()
        .unwrap();
        crate::workers_market::accept_polled_open_interest_event(
            &self.state,
            &self.projection,
            &self.evidence,
            source.capture(event),
            &self.pipeline,
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while self
            .pipeline
            .snapshot()
            .is_none_or(|s| s.open_interest.is_none_or(|v| v.current.is_none()))
        {
            assert!(
                Instant::now() < deadline,
                "actual current OI did not publish"
            );
            std::thread::yield_now();
        }
    }
}

/// Explicit test context isolates dispatcher wiring from the separate parser RED.
pub(super) fn attach_context(
    envelope: &mut ParsedFuturesEvent,
    s: &SharedSettingsSnapshot,
    generation: u64,
) {
    let frame = match &envelope.event {
        MarketEvent::MarkPrice(v) => MarkPriceFrame {
            kind: MarkPriceFrameKind::MarkOnly,
            provider_sequence: v.exchange_time_us,
            event_time_us: v.exchange_time_us,
            receive_time_us: v.received_time_us,
            mark_price_bits: v.mark_price.to_bits(),
            index_price_bits: None,
            estimated_settle_price_bits: None,
            funding_rate_bits: None,
            next_funding_time_us: None,
        },
        MarketEvent::ReferencePrice(v) => MarkPriceFrame {
            kind: MarkPriceFrameKind::Reference,
            provider_sequence: v.source.sequence,
            event_time_us: v.source.event_time_us,
            receive_time_us: v.source.receive_time_us,
            mark_price_bits: v.mark_price.to_bits(),
            index_price_bits: v.index_price.map(f64::to_bits),
            estimated_settle_price_bits: v.estimated_settle_price.map(f64::to_bits),
            funding_rate_bits: v.funding_rate.map(f64::to_bits),
            next_funding_time_us: v.next_funding_time_us,
        },
        _ => panic!("mark frame"),
    };
    let config = AdapterConfig::btcusdt_market();
    envelope.mark = Some(MarkPriceCompanion {
        market_family: config.market_family,
        route: config.route,
        symbol: AdapterPairIdentity::new(&config.symbol).unwrap(),
        pair: AdapterPairIdentity::new(&config.pair).unwrap(),
        source_generation: generation,
        source_revision: s.revision(),
        source_fingerprint: s.fingerprint(),
        frame,
    });
}
