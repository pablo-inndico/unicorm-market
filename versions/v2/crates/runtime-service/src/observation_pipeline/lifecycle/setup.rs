#[cfg(test)]
use crate::observation_pipeline::positioning_source::factory::{GlobalSampler, StartFailure};
use crate::observation_pipeline::{
    ObservationPipeline,
    cleanup::PayloadGate,
    completion::ledger::CompletionLedger,
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    positioning_source::{
        factory::{BinanceGlobalFactory, GlobalSamplerFactory},
        supervisor::PositioningSupervisor,
    },
    reference_source::{
        BinanceReferenceSamplerFactory,
        supervisor::{ReferenceSamplerFactory, ReferenceSourceSupervisor},
    },
    rpi_depth_recorder::RpiDepthRecorderContext,
    rpi_depth_source::BinanceRpiDepthFactory,
    rpi_depth_supervisor::RpiDepthSupervisor,
    status::ObservationCache,
};
use std::{
    path::PathBuf,
    sync::{Arc, RwLock, atomic::AtomicU64},
};
use v2_market_dataset::DatasetRecorderStatus;

#[cfg(test)]
struct IsolatedReferenceSamplerFactory;
#[cfg(test)]
impl ReferenceSamplerFactory for IsolatedReferenceSamplerFactory {
    fn start(
        &self,
        _family: crate::observation_pipeline::reference_source::plan::ReferenceFamily,
        _plan: &crate::observation_pipeline::reference_source::plan::ReferencePlan,
        _source_generation: u64,
    ) -> Result<
        Box<dyn crate::observation_pipeline::reference_source::supervisor::ReferenceSampler>,
        String,
    > {
        Err("external reference sampling is isolated in pipeline tests".to_owned())
    }
}

#[cfg(test)]
struct IsolatedGlobalFactory;
#[cfg(test)]
impl GlobalSamplerFactory for IsolatedGlobalFactory {
    fn start(
        &self,
        _: &v2_runtime_core::SharedSettingsSnapshot,
        _: u64,
        _: Arc<dyn v2_market_data_binance::positioning::GlobalAccountRequestCustody>,
    ) -> Result<Box<dyn GlobalSampler>, StartFailure> {
        Err(StartFailure)
    }
}

impl ObservationPipeline {
    pub(crate) fn new() -> Self {
        Self::configured(
            default_root(),
            None,
            Arc::new(BinanceReferenceSamplerFactory),
            Arc::new(BinanceGlobalFactory),
        )
    }

    pub(crate) fn linked(status: Arc<RwLock<DatasetRecorderStatus>>) -> Self {
        Self::configured(
            default_root(),
            Some(status),
            Arc::new(BinanceReferenceSamplerFactory),
            Arc::new(BinanceGlobalFactory),
        )
    }

    #[cfg(test)]
    pub(crate) fn with_recording_root_and_status(
        root: PathBuf,
        status: Arc<RwLock<DatasetRecorderStatus>>,
    ) -> Self {
        Self::configured(
            root,
            Some(status),
            Arc::new(IsolatedReferenceSamplerFactory),
            Arc::new(IsolatedGlobalFactory),
        )
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn with_positioning_factory(
        factory: Arc<dyn GlobalSamplerFactory>,
    ) -> Self {
        Self::configured(
            default_root(),
            None,
            Arc::new(IsolatedReferenceSamplerFactory),
            factory,
        )
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn with_positioning_recording_root(
        root: PathBuf,
        status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
        factory: Arc<dyn GlobalSamplerFactory>,
    ) -> Self {
        Self::configured(
            root,
            status,
            Arc::new(IsolatedReferenceSamplerFactory),
            factory,
        )
    }

    fn configured(
        root: PathBuf,
        status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
        reference_factory: Arc<dyn ReferenceSamplerFactory>,
        global_factory: Arc<dyn GlobalSamplerFactory>,
    ) -> Self {
        Self {
            active: Arc::new(RwLock::new(None)),
            cache: ObservationCache::new(),
            recording_root: root.clone(),
            base_recorder_status: status.clone(),
            payload_gate: PayloadGate::new(),
            ledger: CompletionLedger::new(),
            activation_epoch: Arc::new(AtomicU64::new(0)),
            rpi_supervisor: Arc::new(RpiDepthSupervisor::start_linked(
                Arc::new(BinanceRpiDepthFactory),
                RpiDepthRecorderContext::linked(root, status),
            )),
            reference_supervisor: Arc::new(
                ReferenceSourceSupervisor::start(reference_factory)
                    .expect("reference-source lifecycle lanes must start"),
            ),
            open_interest_history_supervisor: Arc::new(
                OpenInterestHistorySupervisor::start()
                    .expect("open-interest history lifecycle lane must start"),
            ),
            positioning_supervisor: Arc::new(PositioningSupervisor::start(global_factory)),
            current_open_interest_generation: Arc::new(AtomicU64::new(0)),
            current_open_interest_quality_sequence: Arc::new(AtomicU64::new(0)),
            current_open_interest_status: Arc::new(RwLock::new(None)),
        }
    }

    #[cfg(test)]
    pub(crate) fn active_ingress_for_test(
        &self,
    ) -> crate::observation_pipeline::ingress::ObservationIngress {
        self.active
            .read()
            .expect("observation active ingress lock")
            .as_ref()
            .and_then(|plan| plan.active.as_ref())
            .expect("ordinary payload must be active")
            .ingress
            .clone()
    }

    #[cfg(test)]
    pub(crate) fn native_custody_memory_charge_for_test() -> (usize, usize) {
        (
            crate::observation_pipeline::cleanup::CleanupRoot::fixed_metadata_and_stack_charge(),
            2 * crate::observation_pipeline::cleanup::ACTOR_STACK_BYTES,
        )
    }

    #[cfg(test)]
    pub(crate) fn active_owner_joined_for_test(&self) -> impl Fn() -> bool + Send + 'static {
        let current = self.active.read().unwrap();
        let receipt = current
            .as_ref()
            .unwrap()
            .active
            .as_ref()
            .unwrap()
            .actor
            .receipt()
            .clone();
        move || receipt.read().is_some()
    }

    #[cfg(test)]
    pub(crate) fn ordinary_ready_for_test(
        &self,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
    ) -> bool {
        self.active.try_read().is_ok_and(|current| {
            current.as_ref().is_some_and(|plan| {
                Arc::ptr_eq(&plan.settings, settings)
                    && (plan
                        .settings
                        .candidate()
                        .observation_policy
                        .is_disabled_default()
                        || plan
                            .active
                            .as_ref()
                            .is_some_and(|active| !active.unavailable()))
            })
        })
    }
}

impl Default for ObservationPipeline {
    fn default() -> Self {
        Self::new()
    }
}

fn default_root() -> PathBuf {
    std::env::var("V2_OBSERVATION_DATASET_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("versions/v2/.runtime/observation-dataset"))
}
