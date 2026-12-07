use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use v2_market_data_binance::{
    BinancePublicAdapter, BinanceSpotAdapter, SourceGenerationClock, SourceProvenanceAuthority,
};
use v2_runtime_core::SharedSettingsSnapshot;

#[cfg(feature = "roadmap-5e")]
pub(crate) use crate::market_worker_observation::apply_observation_plan_if_current;
use crate::market_worker_open_interest::ActiveOpenInterestPoller;
use crate::market_worker_retirement::RetiredDepthAdapter;
use crate::market_worker_sources::clear_market_status;
mod market_adapter;
#[cfg(feature = "roadmap-5e")]
use crate::observation_pipeline::ObservationPipeline;
use crate::{
    MarketAdapterAuthority, RuntimeState,
    evidence_pipeline::EvidencePipeline,
    market_adapter_authority,
    market_adapter_control::{
        DepthGenerationTracker, adapter_requires_restart, refresh_adapter_provenance,
        start_futures_adapter,
    },
    operator_projection::OperatorProjection,
};

pub(crate) struct MarketWorker {
    #[cfg(feature = "roadmap-5e")]
    pub(crate) observation: ObservationPipeline,
    pub(crate) public_adapter: Option<BinancePublicAdapter>,
    pub(crate) market_adapter: Option<BinancePublicAdapter>,
    pub(crate) spot_adapter: Option<BinanceSpotAdapter>,
    pub(crate) interest_poller: Option<ActiveOpenInterestPoller>,
    #[cfg(feature = "roadmap-5e")]
    pub(crate) applied_settings_snapshot: Option<SharedSettingsSnapshot>,
    pub(crate) provenance: Option<SourceProvenanceAuthority>,
    pub(crate) retired_depth_adapters: Vec<RetiredDepthAdapter>,
    pub(crate) active_authority: Option<MarketAdapterAuthority>,
    observed_settings_revision: Option<u64>,
    pub(crate) observed_depth_loss_boundaries: u64,
    pub(crate) observed_depth_loss_overflows: u64,
    pub(crate) observed_market_drops: u64,
    pub(crate) observed_spot_drops: u64,
    pub(crate) observed_interest_drops: u64,
    pub(crate) depth_generations: DepthGenerationTracker,
    pub(crate) market_generations: SourceGenerationClock,
    pub(crate) last_deep_refresh: Instant,
}

impl MarketWorker {
    pub(crate) fn new(#[cfg(feature = "roadmap-5e")] observation: ObservationPipeline) -> Self {
        Self {
            #[cfg(feature = "roadmap-5e")]
            observation,
            public_adapter: None,
            market_adapter: None,
            spot_adapter: None,
            interest_poller: None,
            #[cfg(feature = "roadmap-5e")]
            applied_settings_snapshot: None,
            provenance: None,
            retired_depth_adapters: Vec::new(),
            active_authority: None,
            observed_settings_revision: None,
            observed_depth_loss_boundaries: 0,
            observed_depth_loss_overflows: 0,
            observed_market_drops: 0,
            observed_spot_drops: 0,
            observed_interest_drops: 0,
            depth_generations: DepthGenerationTracker::default(),
            market_generations: SourceGenerationClock::default(),
            last_deep_refresh: Instant::now() - Duration::from_secs(60),
        }
    }

    fn run(
        mut self,
        state: Arc<Mutex<RuntimeState>>,
        projection: OperatorProjection,
        evidence: EvidencePipeline,
    ) {
        loop {
            self.poll_retired_depth(&state, &evidence);
            let enabled = state
                .lock()
                .map(|state| state.market_enabled)
                .unwrap_or(false);
            if !enabled {
                self.disabled_turn(&state, &evidence);
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            if !self.apply_settings(&state, &evidence) {
                thread::sleep(Duration::from_millis(2));
                continue;
            }
            if self.active_authority.is_none() {
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            self.ensure_adapters(&state);
            let started = Instant::now();
            let had_work = crate::polling_budget::drain_ready_rounds(
                || self.poll_sources(&state, &projection, &evidence),
                || started.elapsed().as_micros() as u64,
            );
            if had_work {
                thread::yield_now();
            } else {
                thread::sleep(Duration::from_millis(2));
            }
        }
    }

    fn disabled_turn(&mut self, state: &Arc<Mutex<RuntimeState>>, evidence: &EvidencePipeline) {
        self.disable(state, evidence);
        #[cfg(feature = "roadmap-5e")]
        crate::market_worker_observation::maintain_while_market_disabled(state, &self.observation);
    }

    fn disable(&mut self, state: &Arc<Mutex<RuntimeState>>, evidence: &EvidencePipeline) {
        self.clear_adapters(state, evidence);
        self.active_authority = None;
        #[cfg(feature = "roadmap-5e")]
        {
            self.applied_settings_snapshot = None;
        }
        self.provenance = None;
        self.observed_settings_revision = None;
        if let Ok(mut state) = state.lock() {
            clear_market_status(&mut state);
        }
    }

    fn apply_settings(
        &mut self,
        state: &Arc<Mutex<RuntimeState>>,
        evidence: &EvidencePipeline,
    ) -> bool {
        let Some((desired, settings)) =
            state.lock().ok().map(|runtime| market_apply_plan(&runtime))
        else {
            return false;
        };
        let revision = settings.as_ref().map_or(0, |snapshot| snapshot.revision());
        if self.observed_settings_revision == Some(revision) {
            #[cfg(feature = "roadmap-5e")]
            if let Some(settings) = settings.as_ref() {
                return apply_observation_plan_if_current(state, &self.observation, settings);
            }
            return true;
        }
        #[cfg(feature = "roadmap-5e")]
        if let Some(settings) = settings.as_ref() {
            if !apply_observation_plan_if_current(state, &self.observation, settings) {
                return false;
            }
        } else if !market_plan_is_current(state, None) {
            return false;
        }
        #[cfg(not(feature = "roadmap-5e"))]
        if !market_plan_is_current(state, settings.as_ref()) {
            return false;
        }
        let restart = desired.as_ref().is_none_or(|desired| {
            adapter_requires_restart(self.active_authority.as_ref(), desired)
        });
        if restart {
            self.clear_adapters(state, evidence);
            self.provenance = None;
            if let Ok(mut runtime) = state.lock() {
                clear_market_status(&mut runtime);
            }
        }
        if let Some(desired) = desired.as_ref() {
            let provenance = self.provenance.get_or_insert_with(|| {
                SourceProvenanceAuthority::new(desired.source_revision, desired.source_fingerprint)
            });
            refresh_adapter_provenance(
                provenance,
                desired.source_revision,
                desired.source_fingerprint,
            );
        }
        self.active_authority = desired;
        #[cfg(feature = "roadmap-5e")]
        {
            self.applied_settings_snapshot = settings.clone();
        }
        self.observed_settings_revision = Some(revision);
        state
            .lock()
            .ok()
            .is_some_and(|runtime| market_apply_plan_is_current(&runtime, settings.as_ref()))
    }

    fn clear_adapters(&mut self, state: &Arc<Mutex<RuntimeState>>, evidence: &EvidencePipeline) {
        self.retire_active_depth(state, evidence);
        self.market_adapter = None;
        self.spot_adapter = None;
        self.interest_poller = None;
        self.observed_depth_loss_boundaries = 0;
        self.observed_depth_loss_overflows = 0;
        self.observed_market_drops = 0;
        self.observed_spot_drops = 0;
        self.observed_interest_drops = 0;
    }

    fn ensure_adapters(&mut self, state: &Arc<Mutex<RuntimeState>>) {
        let Some(authority) = self.active_authority.as_ref() else {
            return;
        };
        let Some(provenance) = self.provenance.as_ref() else {
            return;
        };
        if self.public_adapter.is_none()
            && let Some(config) = authority.futures_public_config.clone()
        {
            self.public_adapter = start_futures_adapter(
                config,
                state,
                true,
                self.depth_generations.high_water(),
                Some(self.depth_generations.clock()),
                provenance.clone(),
            );
        }
        self.ensure_market_adapter_with(state, start_futures_adapter);
        let Some(authority) = self.active_authority.as_ref() else {
            return;
        };
        let Some(provenance) = self.provenance.as_ref() else {
            return;
        };
        if self.spot_adapter.is_none()
            && let Some(config) = authority.spot_config.clone()
        {
            self.spot_adapter =
                BinanceSpotAdapter::start_with_provenance_authority(config, provenance.clone())
                    .ok();
        }
        self.ensure_open_interest_adapter();
    }
}

fn market_plan_is_current(
    state: &Arc<Mutex<RuntimeState>>,
    settings: Option<&SharedSettingsSnapshot>,
) -> bool {
    state
        .lock()
        .ok()
        .is_some_and(|runtime| market_apply_plan_is_current(&runtime, settings))
}

pub(crate) fn market_apply_plan(
    state: &RuntimeState,
) -> (
    Option<MarketAdapterAuthority>,
    Option<SharedSettingsSnapshot>,
) {
    let settings = state.runtime.applied_settings_snapshot().cloned();
    let authority = market_adapter_authority(state);
    debug_assert!(authority.as_ref().is_none_or(|authority| {
        settings.as_ref().is_some_and(|settings| {
            authority.source_revision == settings.revision()
                && authority.source_fingerprint == settings.fingerprint()
        })
    }));
    (authority, settings)
}

pub(crate) fn market_apply_plan_is_current(
    state: &RuntimeState,
    planned: Option<&SharedSettingsSnapshot>,
) -> bool {
    match (planned, state.runtime.applied_settings_snapshot()) {
        (Some(planned), Some(current)) => Arc::ptr_eq(planned, current),
        (None, None) => true,
        _ => false,
    }
}

pub(crate) fn spawn_market_worker(
    state: Arc<Mutex<RuntimeState>>,
    projection: OperatorProjection,
    evidence: EvidencePipeline,
    #[cfg(feature = "roadmap-5e")] observation: ObservationPipeline,
) {
    thread::Builder::new()
        .name("v2-market-runtime".to_owned())
        .spawn(move || {
            MarketWorker::new(
                #[cfg(feature = "roadmap-5e")]
                observation,
            )
            .run(state, projection, evidence);
        })
        .expect("market runtime worker must start");
}

#[cfg(all(test, feature = "roadmap-5e"))]
#[path = "market_worker_observation_spec.rs"]
mod observation_spec;
