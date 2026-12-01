//! Reuse actual owners and linked recorders with bounded optional capture enabled.
use super::{Kernel, ObservationPipeline, f1, inputs, ownership, reference, rpi_source};
use crate::observation_pipeline::{
    open_interest_source::supervisor::{
        OpenInterestHistorySupervisor, controlled_spec::ControlledHistoryFeed,
    },
    rpi_depth_recorder::RpiDepthRecorderContext,
    rpi_depth_supervisor::RpiDepthSupervisor,
    top_account_source as f2, top_position_source as f3,
};
use std::{
    path::PathBuf,
    sync::{Arc, Weak},
};
use v2_market_dataset::BaseCaptureRunId;
use v2_runtime_core::{DatasetPolicy, SettingsCandidate, SettingsPort};

pub(super) struct Fixture {
    pub kernel: Kernel,
    pub pipeline: ObservationPipeline,
    pub f1: f1::Factory,
    pub f2: f2::fixture::FakeFactory,
    pub f3: f3::fixture::FakeFactory,
    pub reference: reference::Factory,
    pub rpi: rpi_source::Factory,
    pub history: ControlledHistoryFeed,
    pub history_owner: Weak<OpenInterestHistorySupervisor>,
    pub root: PathBuf,
    pub capture: BaseCaptureRunId,
    pub port: SettingsPort,
    pub receipts: ownership::Receipts,
}
impl Fixture {
    pub(super) fn start() -> Self {
        let root = ownership::root();
        let port = SettingsPort::new();
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.stale_after_us = 30_000_000;
        candidate.dataset_policy = DatasetPolicy {
            enabled: true,
            queue_capacity: 32,
            segment_rows: 8192,
            retention_segments: 2,
        };
        let p = &mut candidate.observation_policy;
        p.executed_trade_bridge = true;
        p.reference_price_bridge = true;
        p.current_open_interest_bridge = true;
        p.forced_liquidation_bridge = true;
        p.global_account_ratio_sampler = true;
        p.top_trader_account_ratio_sampler = true;
        p.top_trader_position_ratio_sampler = true;
        p.funding_policy_sampler_enabled = true;
        p.provider_basis_sampler_enabled = true;
        p.rpi_depth_source = true;
        p.historical_open_interest_sampler = true;
        p.companion_recording_enabled = true;
        p.sampled_queue_capacity = 32;
        p.high_rate_queue_capacity = 8192;
        p.depth_queue_capacity = 512;
        p.reference_queue_capacity = 128;
        p.liquidation_queue_capacity = 128;
        let settings = port.apply(candidate).unwrap();
        let mut kernel = Kernel::new(port.clone(), settings.clone(), &root);
        let f1 = f1::Factory::new(settings.clone());
        let f2 = f2::fixture::FakeFactory::default();
        let f3 = f3::fixture::FakeFactory::default();
        let reference = reference::Factory::new(settings.clone());
        let rpi = rpi_source::Factory::new(settings.clone());
        let status = kernel.evidence.recorder_status_handle();
        let mut pipeline = ObservationPipeline::configured(
            root.join("companion"),
            Some(kernel.evidence.capture_link()),
            Arc::new(reference.clone()),
            Arc::new(f1.clone()),
            Arc::new(f2.clone()),
            Arc::new(f3.clone()),
        );
        let cold = std::mem::replace(
            &mut pipeline.rpi_supervisor,
            Arc::new(RpiDepthSupervisor::start_linked(
                Arc::new(rpi.clone()),
                RpiDepthRecorderContext::linked(root.join("companion"), Some(status.clone())),
            )),
        );
        assert_eq!(cold.stop().orphan_workers, 0);
        drop(cold);
        let (controlled, history) =
            OpenInterestHistorySupervisor::controlled_for_test(settings.clone()).unwrap();
        let controlled = Arc::new(controlled);
        let history_owner = Arc::downgrade(&controlled);
        let cold = std::mem::replace(&mut pipeline.open_interest_history_supervisor, controlled);
        drop(cold); // No plan reached the cold production HTTP supervisor.
        kernel.accept(&pipeline, inputs::snapshot(crate::now_us()));
        kernel.accept(&pipeline, inputs::delta(crate::now_us(), 101));
        kernel.accept(&pipeline, inputs::bootstrap_trade(crate::now_us()));
        ownership::until("real base capture initialized", || {
            !status.read().unwrap().capture_run_id.is_empty()
        });
        let capture = BaseCaptureRunId::new(status.read().unwrap().capture_run_id.clone()).unwrap();
        ownership::until("linked recorders ready before source capture", || {
            kernel.plan(&pipeline)
                && pipeline.ordinary_ready_for_test(&settings)
                && f1::recorders_ready(&pipeline)
                && pipeline.snapshot().is_some_and(|s| {
                    s.families.iter().any(|v| {
                        v.family == v2_market_observation::ObservationFamily::HistoricalOpenInterest
                            && v.telemetry.recorder_available
                    })
                })
        });
        kernel.state.lock().unwrap().market_enabled = true;
        ownership::until("all eleven source-family plans installed", || {
            kernel.plan(&pipeline)
                && history.ready()
                && f1.starts() == 1
                && f2.counters().0 == 1
                && f3.counters().0 == 1
                && reference.started()
                && rpi.started()
        });
        assert!(f2.shares_settings(&settings) && f3.shares_settings(&settings));
        pipeline.advance_current_open_interest_generation();
        let receipts = ownership::Receipts::retain(&pipeline);
        Self {
            kernel,
            pipeline,
            f1,
            f2,
            f3,
            reference,
            rpi,
            history,
            history_owner,
            root,
            capture,
            port,
            receipts,
        }
    }
}
