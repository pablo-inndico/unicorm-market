//! One credential-epoch access seed/receipt; no secret or Settings configuration.
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use v2_market_observation::{
    DataClass, ObservationFamily, ObservationHeader, ProviderSampleIdentity, SourceIdentity,
    positioning::top_account::{
        quality::{TopTraderAccountQuality, TopTraderAccountQualityKind},
        snapshot::TopTraderAccountQualityFact,
    },
};
#[derive(Clone, Copy)]
struct Seed {
    source: SourceIdentity,
    request_sequence: u64,
}
#[derive(Default)]
pub(in crate::observation_pipeline) struct AccessState {
    blocked: AtomicBool,
    seed_claimed: AtomicBool,
    seed: OnceLock<Seed>,
    origin_claimed: AtomicBool,
    origin: OnceLock<TopTraderAccountQualityFact>,
}
impl AccessState {
    pub(super) fn block(&self) {
        self.blocked.store(true, Ordering::SeqCst);
    }
    pub(super) fn retain_seed(&self, source: SourceIdentity, request_sequence: u64) {
        self.block();
        // Exactly one claimant can call set; no competing initializer can wait here.
        if self
            .seed_claimed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = self.seed.set(Seed {
                source,
                request_sequence,
            });
        }
    }
    pub(super) fn has_pending(&self) -> bool {
        self.seed.get().is_some() && self.origin.get().is_none()
    }
    pub(super) fn assess(&self, sequence: u64, now: u64) {
        let Some(seed) = self.seed.get() else {
            return;
        };
        let q = TopTraderAccountQuality {
            assessment_sequence: sequence,
            assessed_at_us: now,
            kind: TopTraderAccountQualityKind::AccessRejected,
            request_sequence: Some(seed.request_sequence),
            request_started_us: None,
            received_at_us: None,
            period_end_us: None,
            unknown_lineage_overflows: 0,
            sampler_reason: None,
            telemetry: None,
        };
        let Ok(sample) = ProviderSampleIdentity::new(seed.source, 0, now, now) else {
            return;
        };
        let header = ObservationHeader::new(
            DataClass::QualityMetadata,
            ObservationFamily::TopTraderAccountRatio,
            sample,
            q.limitations().iter(),
        );
        if q.matches_header(&header) {
            self.retain(TopTraderAccountQualityFact { header, details: q });
        }
    }
    pub(super) fn retain(&self, fact: TopTraderAccountQualityFact) -> bool {
        self.block();
        if self
            .origin_claimed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = self.origin.set(fact);
        }
        self.origin.get().is_some()
    }
    pub(super) fn blocked(&self) -> bool {
        self.blocked.load(Ordering::SeqCst)
    }
    pub(in crate::observation_pipeline) fn snapshot(
        &self,
    ) -> (bool, Option<TopTraderAccountQualityFact>) {
        // Read origin first: never expose a retained receipt alongside a false gate.
        let origin = self.origin.get().copied();
        (self.blocked(), origin)
    }
}
pub(in crate::observation_pipeline) type SharedAccess = Arc<AccessState>;
