//! New joins compile actual accepted production modules. No old test bodies run.
use analysis_tui_proof::{attachment, cache::*, composition::*, fixture, lane::*};
use std::sync::{Arc, Mutex};
use v2_analysis_contracts::{analysis_channel::*, *};
use v2_market_analysis::*;
use v2_runtime_core::*;
pub struct World {
    pub native: fixture::Harness,
    pub cache: Arc<Mutex<LaneCache>>,
    pub worker: CompositionLane,
    pub authority: CurrentAuthority,
    step: u64,
}
pub struct Delivery {
    pub request: Arc<AnalysisHandoffRequest>,
    pub handoff: Arc<AnalysisHandoffSnapshot>,
    pub context: AnalysisReadContext,
}
pub fn native_seed() -> (fixture::Harness, BookInput) {
    let mut h = fixture::Harness::new();
    let input = h.warm();
    (h, input)
}
impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}
impl World {
    pub fn new() -> Self {
        let (h, input) = native_seed();
        Self::from_seed(h, input)
    }
    pub fn from_seed(h: fixture::Harness, input: BookInput) -> Self {
        let step = h.now / h.settings.operation_profile().policy.decision_cadence_us - 10000;
        let cache = Arc::new(Mutex::new(LaneCache::default()));
        let mut worker = CompositionLane::new(cache.clone(), h.reader.clone());
        let authority = h.authority(&input);
        worker.tick(Capture::Input(input), h.now, || Some(authority.clone()));
        assert!(cache.lock().unwrap().analysis.is_some());
        Self {
            native: h,
            cache,
            worker,
            authority,
            step,
        }
    }
    pub fn advance(&mut self, dispatch_age_us: DurationMicros) {
        self.step += 1;
        let input = self.native.step(self.step);
        let mut authority = self.native.authority(&input);
        authority.assessed_at_us += dispatch_age_us;
        self.worker
            .tick(Capture::Input(input), authority.assessed_at_us, || {
                Some(authority.clone())
            });
        self.authority = authority;
    }
    pub fn current(&self) -> Arc<AnalysisComposition> {
        self.cache
            .lock()
            .unwrap()
            .analytical(&self.authority, self.authority.assessed_at_us)
            .unwrap()
    }
    pub fn context(&self, other_online_bytes: usize) -> AnalysisReadContext {
        let cache = self.cache.lock().unwrap();
        AnalysisReadContext {
            settings: self.native.settings.clone(),
            as_of_us: self.authority.assessed_at_us,
            sources: cache.current_sources.clone(),
            available_bytes: ANALYSIS_TOTAL_BYTES
                .saturating_sub(cache.analysis_owned_bytes)
                .saturating_sub(other_online_bytes),
        }
    }
    pub fn delivery(&self, other_online_bytes: usize) -> Delivery {
        let source = self.current();
        let context = self.context(other_online_bytes);
        let payoff = Arc::new(
            PayoffAuthoritySnapshot::assess(None, Some(&source.opportunity), None, None, &context)
                .unwrap(),
        );
        let request = Arc::new(AnalysisHandoffRequest {
            schema_version: 1,
            source,
            payoff,
        });
        let handoff = prepare_analysis_handoff(request.clone(), None, None, &context).unwrap();
        Delivery {
            request,
            handoff,
            context,
        }
    }
    pub fn frame(&self) -> AnalysisEnvelope {
        let c = self.authority.clone();
        let assessment = attachment::capture(&self.cache, &c, || Some(c.clone()));
        AnalysisEnvelope {
            schema_version: 1,
            measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            assessed_at_us: c.assessed_at_us,
            settings_revision: Some(c.settings.revision()),
            settings_fingerprint: Some(c.settings.fingerprint()),
            sections: AnalysisSections {
                assessment: Some(assessment),
                ..Default::default()
            },
        }
    }
    pub fn online_bytes(&self) -> usize {
        self.cache.lock().unwrap().analysis_owned_bytes
    }
}
