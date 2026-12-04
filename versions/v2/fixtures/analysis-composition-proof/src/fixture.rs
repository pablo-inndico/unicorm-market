use crate::{analysis_provider::*, cache::CurrentAuthority};
use std::sync::{Arc, RwLock};
use v2_analysis_contracts::*;
use v2_runtime_core::*;
pub struct Harness {
    pub settings: SharedSettingsSnapshot,
    pub reader: NativeReader,
    pub owner: NativeOwner,
    pub stage: MarketEvidenceStage,
    pub context: ContextAggregator,
    book: LocalOrderBook,
    pub raw: Arc<RwLock<EvidenceSnapshot>>,
    pub now: u64,
}
impl Harness {
    pub fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.book_analysis.enabled = true;
        c.operation_horizon_us = 300_000_000;
        let settings = SettingsPort::new().apply(c).unwrap();
        let cadence = settings.operation_profile().policy.decision_cadence_us;
        let now = cadence * 10000;
        let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
        let levels = |bid| {
            (1..=2)
                .map(|n| BookLevel {
                    price: if bid {
                        10000. - f64::from(n)
                    } else {
                        10000. + f64::from(n)
                    },
                    quantity: if bid { 2. } else { 1. },
                })
                .collect()
        };
        assert_eq!(
            book.apply_snapshot(1, levels(true), levels(false), now),
            BookApplyOutcome::Applied
        );
        let raw = Arc::new(RwLock::new(EvidenceSnapshot::unavailable()));
        let reader = NativeReader::new(raw.clone());
        Self {
            owner: NativeOwner::new(reader.clone()),
            reader,
            stage: MarketEvidenceStage::from_settings(Some(settings.clone())),
            context: ContextAggregator::from_settings(Some(settings.clone())),
            settings,
            book,
            raw,
            now,
        }
    }
    pub fn step(&mut self, k: u64) -> BookInput {
        self.now = self.settings.operation_profile().policy.decision_cadence_us * (10000 + k);
        let old = self.book.snapshot();
        let delta = DepthDelta {
            symbol: "BTCUSDT".into(),
            first_update_id: if old.previous_final_update_id.is_none() {
                old.last_update_id
            } else {
                old.last_update_id + 1
            },
            final_update_id: old.last_update_id + 1,
            previous_final_update_id: Some(old.last_update_id),
            source_generation: old.source_generation,
            grid: old.grid,
            bids: Vec::new(),
            asks: Vec::new(),
            exchange_time_us: self.now,
            received_time_us: self.now,
        };
        assert_eq!(self.book.apply_delta(&delta), BookApplyOutcome::Applied);
        let market = self.book.snapshot();
        let context = self.context.sample_at(self.now, &market, None);
        self.owner.prepare_loss_scan();
        self.owner.losses_drained();
        self.owner.begin();
        let event = MarketEvent::Depth(delta);
        self.stage.apply(&event, &market, &context);
        self.owner
            .observe_event(&self.settings, &event, &market, self.stage.snapshot());
        let event = MarketEvent::AggressorTrade(AggressorTradeEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".into(),
                sequence: k + 1,
                event_time_us: self.now,
                receive_time_us: self.now,
                source_revision: self.settings.revision(),
                source_fingerprint: self.settings.fingerprint(),
            },
            side: AggressorSide::Buy,
            price: 10000.,
            quantity: 1.,
        });
        self.stage.apply(&event, &market, &context);
        self.owner
            .observe_event(&self.settings, &event, &market, self.stage.snapshot());
        self.stage.refresh_context(self.now, &context);
        self.owner
            .observe_context(&self.settings, &context, &market, self.now);
        *self.raw.write().unwrap() = self.stage.snapshot().clone();
        self.owner.finish(&self.stage, self.now, true);
        BookInput {
            schema_version: 1,
            settings: self.settings.clone(),
            market: Arc::new(market),
            route: "normal-fixture".into(),
            revision: k + 1,
            published_at_us: self.now,
        }
    }
    pub fn warm(&mut self) -> BookInput {
        let p = self.settings.operation_profile().policy;
        let stride = 1;
        let n = p.slow_window_us / (p.decision_cadence_us * stride) + 4;
        assert!(
            n < 1000,
            "this new integration fixture has a finite source budget"
        );
        let mut result = None;
        for k in 0..=n {
            result = Some(self.step(k * stride));
        }
        result.unwrap()
    }
    pub fn authority(&self, i: &BookInput) -> CurrentAuthority {
        CurrentAuthority {
            settings: self.settings.clone(),
            source: i.market.source_state(),
            fence: self.reader.stable_fence(),
            enabled: true,
            assessed_at_us: self.now,
        }
    }
}
