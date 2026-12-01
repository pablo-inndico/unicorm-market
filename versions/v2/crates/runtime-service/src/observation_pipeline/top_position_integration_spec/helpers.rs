//! Mechanical native fixture helpers; no production behavior.
use super::ownership::{Coverage, remember, until};
use super::*;
pub(super) fn peer(p: &ObservationPipeline, s: &v2_runtime_core::SharedSettingsSnapshot) {
    use v2_market_observation::*;
    let now = crate::now_us();
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(s.pair().as_str()).unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    let input = Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(source, 1, now, now).unwrap(),
            [],
        ),
        ObservationPayload::ExecutedTradeRpi {
            side: TradeSide::Buy,
            buyer_is_maker: false,
            price: 100.0,
            total_quantity: 1.0,
            non_rpi_quantity: Some(0.25),
        },
    );
    assert_eq!(
        p.try_publish_direct(input, s),
        ingress::IngressOutcome::Accepted
    );
    until(|| {
        p.cache.try_snapshot().is_some_and(|v| {
            v.families
                .iter()
                .any(|f| f.family == F::ExecutedTrade && f.observed == 1)
        })
    });
}
pub(super) fn current(
    p: &ObservationPipeline,
    s: &v2_runtime_core::SharedSettingsSnapshot,
    receipts: &mut Vec<Arc<completion::JoinReceipt>>,
    coverage: &std::cell::Cell<bool>,
    pending: &std::cell::Cell<bool>,
) {
    eprintln!("F3 phase: apply/maintain revision {}", s.revision());
    until(|| {
        match remember(p, receipts) {
            Coverage::Busy => return false,
            Coverage::Failed => {
                coverage.set(false);
                panic!("unresolved pre-install ownership")
            }
            _ => {}
        }
        pending.set(true);
        let accepted = p.apply_settings(s.clone());
        if accepted {
            let _ = p.maintain_positioning(s.clone());
        }
        until(|| match remember(p, receipts) {
            Coverage::Busy => false,
            Coverage::Failed => {
                coverage.set(false);
                panic!("unresolved post-install ownership")
            }
            _ => true,
        });
        pending.set(false);
        accepted && p.ordinary_ready_for_test(s)
    });
    until(|| p.maintain_positioning(s.clone()));
    eprintln!("F3 phase: ready revision {}", s.revision());
}

pub(super) fn scan(root: &std::path::Path, key: &str) {
    for item in std::fs::read_dir(root).unwrap() {
        let item = item.unwrap();
        if item.file_type().unwrap().is_dir() {
            scan(&item.path(), key);
        } else {
            let data = std::fs::read(item.path()).unwrap();
            assert!(
                !data.windows(key.len()).any(|b| b == key.as_bytes()),
                "private credential entered an owned artifact"
            );
        }
    }
}
pub(super) fn has_parquet(root: &std::path::Path) -> bool {
    std::fs::read_dir(root).unwrap().any(|v| {
        let p = v.unwrap().path();
        if p.is_dir() {
            has_parquet(&p)
        } else {
            p.extension().is_some_and(|e| e == "parquet")
        }
    })
}

use crate::observation_pipeline::top_position_source::{
    factory::{StartFailure, TopSampler, TopSamplerFactory},
    fixture::FakeFactory,
};
use v2_market_data_binance::positioning::{MarketDataCredential, TopTraderPositionRequestCustody};
pub(super) struct ProbeFactory {
    pub(super) fake: FakeFactory,
    pub(super) credential: MarketDataCredential,
}
impl TopSamplerFactory for ProbeFactory {
    fn start(
        &self,
        s: &v2_runtime_core::SharedSettingsSnapshot,
        g: u64,
        c: Arc<dyn TopTraderPositionRequestCustody>,
    ) -> Result<Box<dyn TopSampler>, StartFailure> {
        assert_eq!(self.credential.rotation_generation(), 7);
        self.fake.start(s, g, c)
    }
}

/// Drive the same repeated maintenance as production while awaiting F3, not F1 acknowledgement.
pub(super) fn live(
    pipeline: &ObservationPipeline,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    mut ready: impl FnMut() -> bool,
) {
    until(|| {
        let _ = pipeline.maintain_positioning(settings.clone());
        ready()
    });
}
