use super::{
    inputs::{self, FAMILIES},
    ownership::{Receipt, until},
    sources::Ports,
};
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::{
    ObservationPipeline,
    ingress::IngressOutcome,
    plan::InstallOutcome,
    reference_source::{
        plan::{ReferenceFamily, ReferencePlan},
        supervisor::ReferenceSourceSupervisor,
    },
    rpi_depth_recorder::RpiDepthRecorderContext,
    rpi_depth_supervisor::RpiDepthSupervisor,
};
use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};
use v2_market_observation::{ObservationFamily, ObservationSnapshot};
use v2_runtime_core::{ObservationPolicy, SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
pub(super) struct Fixture {
    pub port: SettingsPort,
    pub settings: SharedSettingsSnapshot,
    pub sources: Ports,
    pub receipts: Vec<Receipt>,
    pub root: PathBuf,
    pipeline: Option<ObservationPipeline>,
    owned_root: PathBuf,
    _capture: CaptureFixture,
}
impl Fixture {
    pub fn new() -> Self {
        let port = SettingsPort::new();
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = false;
        let p = &mut c.observation_policy;
        p.executed_trade_bridge = true;
        p.reference_price_bridge = true;
        p.current_open_interest_bridge = true;
        p.forced_liquidation_bridge = true;
        p.funding_policy_sampler_enabled = true;
        p.provider_basis_sampler_enabled = true;
        p.rpi_depth_source = true;
        p.operator_appendix_enabled = true;
        let settings = port.apply(c).unwrap();
        let owned_root = super::ownership::root("memory");
        let root = owned_root.join("market");
        let sources = Ports::default();
        let status = CaptureFixture::new(
            &settings,
            Arc::new(RwLock::new(
                crate::evidence_recorder::empty_recorder_status(),
            )),
        );
        let mut pipeline =
            ObservationPipeline::with_recording_root_and_status(root.clone(), status.link());
        let old = std::mem::replace(
            &mut pipeline.reference_supervisor,
            Arc::new(ReferenceSourceSupervisor::start(Arc::new(sources.clone())).unwrap()),
        );
        assert_eq!(old.stop().orphan_lanes, 0);
        drop(old);
        let old = std::mem::replace(
            &mut pipeline.rpi_supervisor,
            Arc::new(RpiDepthSupervisor::start_linked(
                Arc::new(sources.clone()),
                RpiDepthRecorderContext::linked(root.clone(), Some(status.metadata())),
            )),
        );
        assert_eq!(old.stop().orphan_workers, 0);
        drop(old);
        let mut f = Self {
            port,
            settings: settings.clone(),
            sources,
            receipts: vec![],
            root,
            pipeline: Some(pipeline),
            owned_root,
            _capture: status,
        };
        f.activate(&settings);
        f
    }
    pub fn p(&self) -> &ObservationPipeline {
        self.pipeline.as_ref().unwrap()
    }
    pub fn activate(&mut self, settings: &SharedSettingsSnapshot) {
        until("same complete Settings activation", || {
            let _ = self.p().install_settings(settings.clone());
            self.p().ordinary_ready_for_test(settings)
        });
        let receipt = Receipt::retain(self.p());
        if !self.receipts.iter().any(|r| r.epoch == receipt.epoch) {
            self.receipts.push(receipt);
        }
        self.settings = settings.clone();
        until("external-port provenance update", || {
            self.sources
                .current(settings.revision(), settings.fingerprint())
        });
        let observed = self.sources.0.lock().unwrap();
        let plan = ReferencePlan::without_ingress(settings.clone());
        for (index, family) in [
            ReferenceFamily::FundingPolicy,
            ReferenceFamily::ProviderBasis,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                observed.reference[index].key,
                Some(plan.transport_key(family))
            );
        }
        assert_eq!(observed.rpi.pair.as_deref(), Some(settings.pair().as_str()));
        drop(observed);
        let lock = self.p().active.read().unwrap();
        assert!(Arc::ptr_eq(&lock.as_ref().unwrap().settings, settings));
    }
    pub fn install(&self, settings: &SharedSettingsSnapshot) -> InstallOutcome {
        let mut committed = None;
        until("latest plan commit", || {
            let result = self.p().install_settings(settings.clone());
            if matches!(result, InstallOutcome::Rejected) {
                false
            } else {
                committed = Some(result);
                true
            }
        });
        committed.unwrap()
    }
    pub fn snapshot(&self) -> Arc<ObservationSnapshot> {
        let mut found = None;
        until("current immutable snapshot", || {
            found = self.p().snapshot().filter(|s| {
                s.settings_revision == self.settings.revision()
                    && s.settings_fingerprint == self.settings.fingerprint()
            });
            found.is_some()
        });
        found.unwrap()
    }
    pub fn send(&self, sequence: u64) {
        for family in FAMILIES {
            let outcome = if family == ObservationFamily::ExecutedTrade {
                let parsed = inputs::trade(&self.settings, sequence);
                self.p().try_publish_accepted_with_companion(
                    &parsed.event,
                    Some(parsed.companion),
                    &self.settings,
                )
            } else {
                self.p().try_publish_direct(
                    inputs::input(&self.settings, family, sequence),
                    &self.settings,
                )
            };
            assert_eq!(outcome, IngressOutcome::Accepted);
        }
        until("four family applications published", || {
            self.p().snapshot().is_some_and(|s| {
                s.settings_revision == self.settings.revision()
                    && FAMILIES.into_iter().all(|family| {
                        s.families
                            .iter()
                            .any(|f| f.family == family && f.last_sequence == sequence)
                    })
            })
        });
    }
    pub fn counts(&self) -> Vec<(ObservationFamily, u64, u64, u64)> {
        self.snapshot()
            .families
            .iter()
            .map(|f| (f.family, f.observed, f.lost, f.last_sequence))
            .collect()
    }
    pub fn assert_sources(&self, counts: [(u64, u64); 3]) {
        assert_eq!(self.sources.counts(), counts);
        assert!(
            self.sources
                .current(self.settings.revision(), self.settings.fingerprint())
        );
    }
    pub fn finish(&mut self) {
        let Some(pipeline) = self.pipeline.take() else {
            return;
        };
        let mut c = self.settings.candidate().clone();
        c.observation_policy = ObservationPolicy::disabled();
        let disabled = self.port.apply(c).unwrap();
        until("disabled plan committed", || {
            !matches!(
                pipeline.install_settings(disabled.clone()),
                InstallOutcome::Rejected
            )
        });
        assert_eq!(pipeline.rpi_supervisor.stop().orphan_workers, 0);
        assert_eq!(pipeline.reference_supervisor.stop().orphan_lanes, 0);
        assert!(pipeline.positioning_supervisor.stop_complete_for_test());
        assert!(pipeline.top_account_supervisor.stop_complete_for_test());
        assert!(pipeline.top_position_supervisor.stop_complete_for_test());
        drop(pipeline);
        until("actual owner/child joins and payload release", || {
            self.receipts.iter().all(Receipt::complete)
        });
        for receipt in &self.receipts {
            receipt.verify();
        }
        assert!(
            self.sources
                .counts()
                .into_iter()
                .all(|(start, stop)| start == stop)
        );
        assert!(
            !self.root.exists(),
            "memory-only lifecycle unexpectedly created market history"
        );
        std::fs::remove_dir(&self.owned_root).unwrap();
        println!(
            "LIFECYCLE_CLEANUP owners={} source_starts_equal_stops=true actual_receipts=true",
            self.receipts.len()
        );
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.pipeline.is_some() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.finish()));
            if result.is_err() {
                eprintln!("LIFECYCLE_FIXTURE cleanup failed; owned test process must be reaped");
            }
        }
    }
}
