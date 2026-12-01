//! Healthy deterministic funding/basis backends over existing external ports.
use crate::observation_pipeline::reference_source::{
    self,
    plan::{ReferenceFamily, ReferencePlan},
    supervisor::{ReferenceSampler, ReferenceSamplerFactory, ReferenceSamplerStatus},
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use v2_market_data_binance::{
    FundingPolicyDisposition, FundingPolicySample, ProviderBasisResponse,
};
use v2_market_observation::{SampledSourceReason, SampledSourceState, TypedObservation};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Default)]
struct Lane {
    starts: u64,
    stops: u64,
    generation: u64,
    sequence: u64,
    outputs: VecDeque<TypedObservation>,
}
#[derive(Clone)]
pub(super) struct Factory {
    expected: SharedSettingsSnapshot,
    output_limit: usize,
    lanes: Arc<Mutex<[Lane; 2]>>,
}
struct Sampler {
    factory: Factory,
    family: ReferenceFamily,
    stopped: bool,
}
fn index(family: ReferenceFamily) -> usize {
    match family {
        ReferenceFamily::FundingPolicy => 0,
        ReferenceFamily::ProviderBasis => 1,
    }
}
impl Factory {
    pub(super) fn new(expected: SharedSettingsSnapshot) -> Self {
        Self {
            expected,
            output_limit: 2,
            lanes: Arc::new(Mutex::new([Lane::default(), Lane::default()])),
        }
    }
    pub(super) fn with_output_limit(expected: SharedSettingsSnapshot, limit: usize) -> Self {
        assert!((2..=32).contains(&limit));
        let mut factory = Self::new(expected);
        factory.output_limit = limit;
        for lane in factory.lanes.lock().unwrap().iter_mut() {
            lane.outputs.reserve(limit);
        }
        factory
    }
    pub(super) fn started(&self) -> bool {
        self.lanes.lock().unwrap().iter().all(|v| v.starts == 1)
    }
    pub(super) fn closed(&self) -> bool {
        self.lanes
            .lock()
            .unwrap()
            .iter()
            .all(|v| v.starts == v.stops && v.outputs.is_empty())
    }
    pub(super) fn emit(&self, now: u64) {
        let mut lanes = self.lanes.lock().unwrap();
        for family in [
            ReferenceFamily::FundingPolicy,
            ReferenceFamily::ProviderBasis,
        ] {
            let lane = &mut lanes[index(family)];
            assert_eq!(lane.starts, 1);
            assert!(lane.outputs.len() < self.output_limit);
            lane.sequence += 1;
            let sequence = lane.sequence;
            let generation = lane.generation;
            let observation = match family {
                ReferenceFamily::FundingPolicy => reference_source::funding_observation(
                    FundingPolicyDisposition::Reported(FundingPolicySample {
                        symbol: self.expected.pair().as_str().into(),
                        adjusted_rate_cap: 0.0075,
                        adjusted_rate_floor: -0.0075,
                        funding_interval_hours: 8,
                        request_started_us: now - 1,
                        received_at_us: now,
                        source_revision: self.expected.revision(),
                        source_fingerprint: self.expected.fingerprint(),
                        sampler_generation: generation,
                        request_sequence: sequence,
                    }),
                ),
                ReferenceFamily::ProviderBasis => {
                    reference_source::basis_observation(ProviderBasisResponse {
                        pair: self.expected.pair().as_str().into(),
                        contract_type: "PERPETUAL".into(),
                        period: "5m".into(),
                        index_price: 20_000.0,
                        futures_price: 20_000.0 + sequence as f64,
                        absolute_basis: sequence as f64,
                        basis_rate: sequence as f64 / 20_000.0,
                        annualized_basis_rate: None,
                        period_start_us: (now / 300_000_000 - 1) * 300_000_000,
                        request_started_us: now - 1,
                        received_at_us: now,
                        source_revision: self.expected.revision(),
                        source_fingerprint: self.expected.fingerprint(),
                        sampler_generation: generation,
                        request_sequence: sequence,
                    })
                }
            }
            .expect("valid reference provider fixture");
            lane.outputs.push_back(observation);
        }
    }
}
impl ReferenceSamplerFactory for Factory {
    fn start(
        &self,
        family: ReferenceFamily,
        plan: &ReferencePlan,
        generation: u64,
    ) -> Result<Box<dyn ReferenceSampler>, String> {
        // The existing plan exposes identity, not its private Arc. Do not claim
        // pointer proof for this external port; facts retain our full Settings.
        assert_eq!(
            (plan.revision(), plan.fingerprint()),
            (self.expected.revision(), self.expected.fingerprint())
        );
        let mut lanes = self.lanes.lock().unwrap();
        let lane = &mut lanes[index(family)];
        lane.starts += 1;
        lane.generation = generation;
        Ok(Box::new(Sampler {
            factory: self.clone(),
            family,
            stopped: false,
        }))
    }
}
impl ReferenceSampler for Sampler {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        assert_eq!(
            (revision, fingerprint),
            (
                self.factory.expected.revision(),
                self.factory.expected.fingerprint()
            )
        );
    }
    fn poll(&mut self) -> Result<Option<TypedObservation>, String> {
        Ok(self.factory.lanes.lock().unwrap()[index(self.family)]
            .outputs
            .pop_front())
    }
    fn status(&self) -> Option<ReferenceSamplerStatus> {
        let lanes = self.factory.lanes.lock().unwrap();
        let lane = &lanes[index(self.family)];
        Some(ReferenceSamplerStatus {
            state: if lane.sequence == 0 {
                SampledSourceState::Starting
            } else {
                SampledSourceState::Healthy
            },
            reason: SampledSourceReason::None,
            source_revision: self.factory.expected.revision(),
            source_fingerprint: self.factory.expected.fingerprint(),
            sampler_generation: lane.generation,
            request_sequence: lane.sequence,
            requests: lane.sequence,
            provider_weight: 0,
            rate_limits: 0,
            queue_depth: lane.outputs.len(),
            queue_high_water: usize::from(lane.sequence > 0),
            dropped_outputs: 0,
            backoff_us: 0,
        })
    }
    fn shutdown(&mut self) -> Result<(), String> {
        if !self.stopped {
            self.stopped = true;
            let mut lanes = self.factory.lanes.lock().unwrap();
            let lane = &mut lanes[index(self.family)];
            lane.stops += 1;
            assert!(
                lane.outputs.is_empty(),
                "unconsumed reference fixture output at stop"
            );
        }
        Ok(())
    }
}
impl Drop for Sampler {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
