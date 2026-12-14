//! Actual runtime owners and source ports, with optional recording explicitly OFF.
use super::{Kernel, ObservationPipeline, f1, inputs, ownership::until, reference, rpi_source};
use crate::observation_pipeline::{
    completion::{JoinDisposition, JoinReceipt, OwnerCompletion},
    rpi_depth_recorder::RpiDepthRecorderContext,
    rpi_depth_supervisor::RpiDepthSupervisor,
    top_account_source as f2, top_position_source as f3,
};
use std::{path::PathBuf, sync::Arc};
use v2_runtime_core::{ObservationPolicy, SettingsCandidate, SettingsPort};

pub(super) struct Fixture {
    pub kernel: Kernel,
    pub pipeline: ObservationPipeline,
    pub f1: f1::Factory,
    pub f2: f2::fixture::FakeFactory,
    pub f3: f3::fixture::FakeFactory,
    pub reference: reference::Factory,
    pub rpi: rpi_source::Factory,
    pub root: PathBuf,
    port: SettingsPort,
    parent: Arc<JoinReceipt>,
    child: Arc<JoinReceipt>,
    completion: Arc<OwnerCompletion>,
}
impl Fixture {
    pub(super) fn start() -> Self {
        let root = super::ownership::root();
        let port = SettingsPort::new();
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.dataset_policy.enabled = false;
        candidate.stale_after_us = 30_000_000;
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
        p.companion_recording_enabled = false;
        p.sampled_queue_capacity = 32;
        p.high_rate_queue_capacity = 8192;
        p.depth_queue_capacity = 512;
        p.reference_queue_capacity = 128;
        p.liquidation_queue_capacity = 128;
        // This first qualification does not activate the network-only historical
        // sampler. Dataset-only history remains an explicit9.5 obligation.
        let settings = port.apply(candidate).unwrap();
        let mut kernel = Kernel::new(port.clone(), settings.clone(), &root);
        let f1 = f1::Factory::new(settings.clone());
        let f2 = f2::fixture::FakeFactory::default();
        let f3 = f3::fixture::FakeFactory::default();
        let reference = reference::Factory::new(settings.clone());
        let rpi = rpi_source::Factory::new(settings.clone());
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
                RpiDepthRecorderContext::linked(
                    root.join("companion"),
                    Some(kernel.evidence.recorder_status_handle()),
                ),
            )),
        );
        assert_eq!(cold.stop().orphan_workers, 0);
        drop(cold);
        kernel.accept(&pipeline, inputs::snapshot(crate::now_us()));
        kernel.accept(&pipeline, inputs::delta(crate::now_us(), 101));
        kernel.accept(&pipeline, inputs::bootstrap_trade(crate::now_us()));
        kernel.state.lock().unwrap().market_enabled = true;
        until("mixed source factories and ordinary owner active", || {
            kernel.plan(&pipeline)
                && pipeline.ordinary_ready_for_test(&settings)
                && f1.starts() == 1
                && f2.counters().0 == 1
                && f3.counters().0 == 1
                && reference.started()
                && rpi.started()
        });
        assert!(f2.shares_settings(&settings) && f3.shares_settings(&settings));
        pipeline.advance_current_open_interest_generation();
        let (parent, child, completion) = {
            let current = pipeline.active.read().unwrap();
            let a = current.as_ref().unwrap().active.as_ref().unwrap();
            (
                a.actor.receipt().clone(),
                a.child.receipt().clone(),
                a.completion.clone(),
            )
        };
        Self {
            kernel,
            pipeline,
            f1,
            f2,
            f3,
            reference,
            rpi,
            root,
            port,
            parent,
            child,
            completion,
        }
    }

    pub(super) fn close(self) {
        self.pipeline.observe_capture(false);
        assert!(
            self.pipeline
                .positioning_supervisor
                .stop_complete_for_test()
        );
        assert!(
            self.pipeline
                .top_account_supervisor
                .stop_complete_for_test()
        );
        assert!(
            self.pipeline
                .top_position_supervisor
                .stop_complete_for_test()
        );
        assert_eq!(self.pipeline.reference_supervisor.stop().orphan_lanes, 0);
        assert_eq!(self.pipeline.rpi_supervisor.stop().orphan_workers, 0);
        assert_eq!((self.f1.starts(), self.f1.stops()), (1, 1));
        assert_eq!((self.f2.counters().0, self.f2.counters().1), (1, 1));
        assert_eq!((self.f3.counters().0, self.f3.counters().1), (1, 1));
        assert!(self.reference.closed() && self.rpi.closed());
        let mut disabled = self.kernel.settings.candidate().clone();
        disabled.observation_policy = ObservationPolicy::disabled();
        let stopped = self.port.apply(disabled).unwrap();
        until("mixed ordinary owner retirement", || {
            self.pipeline.apply_settings(stopped.clone())
        });
        drop(self.pipeline);
        until("mixed owner and child terminal receipts", || {
            self.completion.finished()
                && self.parent.read().is_some()
                && self.child.read().is_some()
        });
        assert!(
            matches!(self.parent.read(), Some(JoinDisposition::Joined(e))
            if e.cleanup_complete() && e.result().is_ok())
        );
        assert!(matches!(
            self.child.read(),
            Some(JoinDisposition::NotSpawned(Ok(())))
        ));
        assert!(self.completion.read().unwrap().result().is_ok());
        drop(self.kernel);
        assert!(!self.root.join("base").exists());
        assert!(!self.root.join("companion").exists());
        println!(
            "JOINT_LOAD_FIXTURE native_sources_joined=true ordinary_joined=true recorder_child=not_spawned legacy_evidence_projection=process_reap"
        );
    }
}
