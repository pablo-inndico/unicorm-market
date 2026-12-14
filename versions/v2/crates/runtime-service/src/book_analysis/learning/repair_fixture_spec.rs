#![allow(dead_code)]
use super::*;
pub const START: u64 = 4_000_000_000;
pub fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap()
}
pub fn market() -> MarketStateSnapshot {
    let mut b = LocalOrderBook::new("BTCUSDT", BookDepth::L1000);
    b.apply_snapshot(
        100,
        (1..=1000)
            .map(|i| BookLevel {
                price: 10000. - i as f64,
                quantity: 2.,
            })
            .collect(),
        (1..=1000)
            .map(|i| BookLevel {
                price: 10000. + i as f64,
                quantity: 1.,
            })
            .collect(),
        START,
    );
    let m = b.snapshot();
    assert_eq!(
        m.validity,
        BookValidity::Valid,
        "native proof fixture must have a valid exact-grid book"
    );
    m
}
pub struct World {
    pub s: SharedSettingsSnapshot,
    pub context: ContextAggregator,
    pub stage: MarketEvidenceStage,
    pub reader: NativeReader,
    pub owner: NativeOwner,
    pub native: Arc<RwLock<EvidenceSnapshot>>,
    pub market: MarketStateSnapshot,
}
impl World {
    pub fn new() -> Self {
        let s = settings();
        let native = Arc::new(RwLock::new(EvidenceSnapshot::unavailable()));
        let reader = NativeReader::new(native.clone());
        Self {
            context: ContextAggregator::from_settings(Some(s.clone())),
            stage: MarketEvidenceStage::with_resources(
                Some(s.clone()),
                EvidenceResourcePolicy::ActiveWindowV1,
            ),
            owner: NativeOwner::new(reader.clone()),
            reader,
            native,
            market: market(),
            s,
        }
    }
    pub fn tick(&mut self, i: u64, publish_context: bool) -> u64 {
        self.tick_with_exchange_lead(i, publish_context, 0)
    }
    /// Publishes a context stamp whose exchange event time leads local calculation.
    pub fn tick_with_exchange_lead(&mut self, i: u64, publish_context: bool, lead: u64) -> u64 {
        let at = START + i * 5_000_000;
        self.market.source_generation = 1 + i / 12;
        self.market.last_update_id = 100 + i * 2;
        self.market.last_exchange_time_us = at + lead;
        self.market.last_receive_time_us = at;
        let c = self.context.sample_at(at, &self.market, None);
        self.owner.prepare_loss_scan();
        self.owner.begin();
        self.owner.losses_drained();
        self.stage.refresh_context(at, &c);
        if publish_context {
            self.owner.observe_context(&self.s, &c, &self.market, at);
        }
        let depth = MarketEvent::Depth(DepthDelta {
            symbol: "BTCUSDT".into(),
            first_update_id: self.market.last_update_id,
            final_update_id: self.market.last_update_id,
            previous_final_update_id: None,
            source_generation: self.market.source_generation,
            grid: self.market.grid,
            bids: vec![],
            asks: vec![],
            exchange_time_us: at,
            received_time_us: at,
        });
        let trade = MarketEvent::AggressorTrade(AggressorTradeEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".into(),
                sequence: i + 1,
                event_time_us: at,
                receive_time_us: at,
                source_revision: self.s.revision(),
                source_fingerprint: self.s.fingerprint(),
            },
            side: AggressorSide::Buy,
            price: 10000.,
            quantity: 1.,
        });
        for e in [depth, trade] {
            self.stage.apply(&e, &self.market, &c);
            self.owner
                .observe_event(&self.s, &e, &self.market, self.stage.snapshot());
        }
        *self.native.write().unwrap() = self.stage.snapshot().clone();
        self.owner.finish(&self.stage, at, true);
        at
    }
}
