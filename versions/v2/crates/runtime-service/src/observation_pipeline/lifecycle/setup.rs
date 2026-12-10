use crate::evidence_pipeline_worker::RecorderCaptureLink;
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

#[cfg(test)]
mod test_support;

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
            Arc::new(super::super::top_account_source::factory::BinanceTopFactory::default()),
            Arc::new(super::super::top_position_source::factory::BinanceTopFactory::default()),
        )
    }

    pub(crate) fn linked(status: RecorderCaptureLink) -> Self {
        Self::configured(
            default_root(),
            Some(status),
            Arc::new(BinanceReferenceSamplerFactory),
            Arc::new(BinanceGlobalFactory),
            Arc::new(super::super::top_account_source::factory::BinanceTopFactory::default()),
            Arc::new(super::super::top_position_source::factory::BinanceTopFactory::default()),
        )
    }

    #[cfg(test)]
    pub(crate) fn with_recording_root_and_status(
        root: PathBuf,
        status: RecorderCaptureLink,
    ) -> Self {
        Self::configured(
            root,
            Some(status),
            Arc::new(IsolatedReferenceSamplerFactory),
            Arc::new(IsolatedGlobalFactory),
            Arc::new(super::super::top_account_source::factory::BinanceTopFactory::default()),
            Arc::new(super::super::top_position_source::factory::BinanceTopFactory::default()),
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
            Arc::new(super::super::top_account_source::factory::BinanceTopFactory::default()),
            Arc::new(super::super::top_position_source::factory::BinanceTopFactory::default()),
        )
    }

    #[cfg(test)]
    pub(in crate::observation_pipeline) fn with_positioning_recording_root(
        root: PathBuf,
        status: Option<RecorderCaptureLink>,
        factory: Arc<dyn GlobalSamplerFactory>,
    ) -> Self {
        Self::configured(
            root,
            status,
            Arc::new(IsolatedReferenceSamplerFactory),
            factory,
            Arc::new(super::super::top_account_source::factory::BinanceTopFactory::default()),
            Arc::new(super::super::top_position_source::factory::BinanceTopFactory::default()),
        )
    }

    fn configured(
        root: PathBuf,
        status: Option<RecorderCaptureLink>,
        reference_factory: Arc<dyn ReferenceSamplerFactory>,
        global_factory: Arc<dyn GlobalSamplerFactory>,
        top_factory: Arc<dyn super::super::top_account_source::factory::TopSamplerFactory>,
        position_factory: Arc<dyn super::super::top_position_source::factory::TopSamplerFactory>,
    ) -> Self {
        let capture_link = status.clone();
        let status = status.as_ref().map(RecorderCaptureLink::metadata);
        Self {
            active: Arc::new(RwLock::new(None)),
            cache: ObservationCache::new(),
            recording_root: root.clone(),
            base_recorder_status: status.clone(),
            base_capture_link: capture_link,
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
            top_account_supervisor: Arc::new(
                super::super::top_account_source::supervisor::TopAccountSupervisor::start(
                    top_factory,
                ),
            ),
            top_position_supervisor: Arc::new(
                super::super::top_position_source::supervisor::TopPositionSupervisor::start(
                    position_factory,
                ),
            ),
            current_open_interest_generation: Arc::new(AtomicU64::new(0)),
            current_open_interest_quality_sequence: Arc::new(AtomicU64::new(0)),
            current_open_interest_status: Arc::new(RwLock::new(None)),
        }
    }

    pub(crate) fn linked_with_top_account_credential(
        status: RecorderCaptureLink,
        credential: Option<v2_market_data_binance::positioning::MarketDataCredential>,
    ) -> Self {
        if credential.is_none() {
            return Self::linked(status);
        }
        Self::configured(
            default_root(),
            Some(status),
            Arc::new(BinanceReferenceSamplerFactory),
            Arc::new(BinanceGlobalFactory),
            Arc::new(super::super::top_account_source::factory::BinanceTopFactory { credential }),
            Arc::new(super::super::top_position_source::factory::BinanceTopFactory::default()),
        )
    }
    #[cfg(test)]
    pub(in crate::observation_pipeline) fn with_top_account_recording_root(
        root: PathBuf,
        status: Option<RecorderCaptureLink>,
        factory: Arc<dyn super::super::top_account_source::factory::TopSamplerFactory>,
    ) -> Self {
        Self::configured(
            root,
            status,
            Arc::new(IsolatedReferenceSamplerFactory),
            Arc::new(IsolatedGlobalFactory),
            factory,
            Arc::new(super::super::top_position_source::factory::BinanceTopFactory::default()),
        )
    }
    pub(crate) fn linked_with_positioning_credentials(
        status: RecorderCaptureLink,
        account: Option<v2_market_data_binance::positioning::MarketDataCredential>,
        position: Option<v2_market_data_binance::positioning::MarketDataCredential>,
    ) -> Self {
        if position.is_none() {
            return Self::linked_with_top_account_credential(status, account);
        }
        Self::configured(
            default_root(),
            Some(status),
            Arc::new(BinanceReferenceSamplerFactory),
            Arc::new(BinanceGlobalFactory),
            Arc::new(
                super::super::top_account_source::factory::BinanceTopFactory {
                    credential: account,
                },
            ),
            Arc::new(
                super::super::top_position_source::factory::BinanceTopFactory {
                    credential: position,
                },
            ),
        )
    }
    #[cfg(test)]
    pub(in crate::observation_pipeline) fn with_top_position_recording_root(
        root: PathBuf,
        status: Option<RecorderCaptureLink>,
        factory: Arc<dyn super::super::top_position_source::factory::TopSamplerFactory>,
    ) -> Self {
        Self::configured(
            root,
            status,
            Arc::new(IsolatedReferenceSamplerFactory),
            Arc::new(IsolatedGlobalFactory),
            Arc::new(super::super::top_account_source::factory::BinanceTopFactory::default()),
            factory,
        )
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
#[cfg(test)]
#[path = "joint_credentials_spec.rs"]
mod joint_credentials_spec;
