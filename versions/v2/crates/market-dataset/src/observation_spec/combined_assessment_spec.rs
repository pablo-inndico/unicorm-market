use super::*;
use crate::{ObservationLossLineage, ReferenceRecordContext, replay_with_observations_at};
use v2_market_observation::{
    DivergencePolicy, ProviderBasisPolicy, ReferenceAdmission, ReferenceFactBatch,
    ReferenceObservationReducer,
};

struct Capture {
    base_root: PathBuf,
    companion: PathBuf,
    base_run: PathBuf,
    settings: v2_runtime_core::SharedSettingsSnapshot,
    recorder: Option<ObservationRecorderSet>,
}

impl Capture {
    fn new(base_time_us: u64) -> Self {
        let base_root = root("combined-assessment-base");
        let companion = root("combined-assessment-companion");
        let settings = settings();
        let base = AsyncDatasetRecorder::start(settings.clone(), base_root.clone()).unwrap();
        let id = BaseCaptureRunId::new(base.status().capture_run_id).unwrap();
        if base_time_us == 0 {
            base.try_record(DatasetRecord::from_evidence(
                &EvidenceSnapshot::unavailable(),
            ));
        } else {
            let context = v2_runtime_core::ContextAggregator::from_settings(None).snapshot();
            let mut stage = v2_runtime_core::MarketEvidenceStage::from_settings(None);
            stage.refresh_context(base_time_us, &context);
            base.try_record(DatasetRecord::from_context_evidence(
                stage.snapshot(),
                stage.replay_policy(),
                &context,
            ));
        }
        drop(base);
        let base_run = base_root.join(id.as_str());
        assert!(
            crate::verify_capture_run(&base_run).complete,
            "valid semantic base fixture"
        );
        let recorder =
            ObservationRecorderSet::start(companion.clone(), settings.clone(), id, 8, 4).unwrap();
        Self {
            base_root,
            companion,
            base_run,
            settings,
            recorder: Some(recorder),
        }
    }

    fn close(&mut self) {
        self.recorder.take().unwrap().close().unwrap();
    }

    fn full(&self) -> Result<crate::CompanionReplay, crate::ObservationReplayError> {
        replay_with_observations(
            &self.base_run,
            &self.companion,
            self.settings.revision(),
            self.settings.fingerprint(),
        )
    }

    fn at(&self, time_us: u64) -> Result<crate::CompanionReplay, crate::ObservationReplayError> {
        replay_with_observations_at(
            &self.base_run,
            &self.companion,
            self.settings.revision(),
            self.settings.fingerprint(),
            time_us,
        )
    }

    fn record(&self, family: ObservationFamily, sequence: u64, time_us: u64) {
        assert_eq!(
            self.recorder.as_ref().unwrap().try_record(
                observation(&self.settings, family, sequence, time_us),
                self.settings.clone(),
            ),
            ObservationAdmission::Accepted
        );
    }

    fn loss(&self, sequence: u64, time_us: u64) {
        assert_eq!(
            self.recorder.as_ref().unwrap().try_record_loss(
                ObservationFamily::ExecutedTrade,
                ObservationLossLineage::legacy(1, sequence, time_us - 5, time_us),
            ),
            ObservationAdmission::Accepted
        );
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(recorder) = self.recorder.take() {
            let _ = recorder.close();
        }
        for path in [&self.base_root, &self.companion] {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn identity(family: ObservationFamily, suffix: &str) -> String {
    format!("observation/family-{:02}/{suffix}", family.code())
}

#[test]
fn explicit_cut_rejects_reference_admission_after_original_receive() {
    let mut capture = Capture::new(0);
    let row = observation(&capture.settings, ObservationFamily::ReferencePrice, 7, 100);
    let admission = ReferenceAdmission::new(500, 1).unwrap();
    let mut owner = ReferenceObservationReducer::new(
        capture.settings.revision(),
        capture.settings.fingerprint(),
        row.header.sample.source.pair,
        DivergencePolicy::new(1_000, 100).unwrap(),
        ProviderBasisPolicy::new(1_000, 100).unwrap(),
    );
    owner
        .accept_batch(
            &ReferenceFactBatch::from_observation(&row).unwrap(),
            admission,
        )
        .unwrap();
    let context =
        ReferenceRecordContext::from_snapshot(admission, 1_000, 100, &owner.snapshot(500));
    assert_eq!(
        capture
            .recorder
            .as_ref()
            .unwrap()
            .try_record_with_context_lazy(row, capture.settings.clone(), Some(context), || {
                Box::new([])
            },),
        ObservationAdmission::Accepted
    );
    capture.close();
    let full = capture
        .full()
        .expect("complete original semantic reference replay");
    assert_eq!(full.reference_snapshot.unwrap().published_at_us, 500);
    let error = capture
        .at(100)
        .expect_err("a later admission cannot certify an earlier assessment");
    assert_eq!(
        error.first_divergent_input,
        identity(
            ObservationFamily::ReferencePrice,
            "generation-1/sequence-7/reference/admission"
        )
    );
    assert!(error.reason.contains("after replay assessment"));
}

#[test]
fn explicit_cut_rejects_nonhistorical_loss_at_its_original_identity() {
    let mut capture = Capture::new(0);
    capture.loss(3, 200);
    capture.close();
    assert_eq!(capture.full().unwrap().observation_losses, 1);
    let error = capture
        .at(199)
        .expect_err("loss is causal evidence even without retained market rows");
    assert_eq!(
        error.first_divergent_input,
        identity(
            ObservationFamily::ExecutedTrade,
            "loss/generation-1/sequence-3"
        )
    );
    assert!(error.reason.contains("after replay assessment"));
}

#[test]
fn explicit_cut_rejects_future_base_evidence_without_retimestamping_it() {
    let mut capture = Capture::new(200);
    capture.close();
    let full = capture.full().unwrap();
    assert_eq!(full.items[0].receive_time_us(), 200);
    let error = capture
        .at(199)
        .expect_err("base evidence is part of the combined assessment");
    assert!(
        error
            .first_divergent_input
            .starts_with("base/evidence_snapshot/")
    );
    assert!(error.reason.contains("after replay assessment"));
}

#[test]
fn explicit_cut_reports_the_first_future_family_instead_of_mislabeling_it_as_oi() {
    let mut capture = Capture::new(0);
    capture.record(ObservationFamily::ReferencePrice, 9, 300);
    capture.record(ObservationFamily::ExecutedTrade, 8, 200);
    capture.close();
    assert_eq!(capture.full().unwrap().observation_records, 2);
    let error = capture.at(100).unwrap_err();
    assert_eq!(
        error.first_divergent_input,
        identity(ObservationFamily::ExecutedTrade, "generation-1/sequence-8")
    );
}

#[test]
fn explicit_cut_cannot_assign_a_time_to_nonhistorical_loss_overflow() {
    let mut capture = Capture::new(0);
    assert_eq!(
        capture
            .recorder
            .as_ref()
            .unwrap()
            .try_record_lineage_overflow(ObservationFamily::ExecutedTrade, 1,),
        ObservationAdmission::Accepted
    );
    capture.close();
    assert_eq!(capture.full().unwrap().observation_losses, 1);
    let error = capture
        .at(u64::MAX)
        .expect_err("an explicit maximum cut still requires timed evidence");
    assert_eq!(
        error.first_divergent_input,
        identity(ObservationFamily::ExecutedTrade, "loss-overflow")
    );
    assert!(error.reason.contains("untimed"));
}

#[test]
fn inclusive_cut_and_full_capture_preserve_original_rows_and_loss_clocks() {
    let mut capture = Capture::new(0);
    capture.record(ObservationFamily::ExecutedTrade, 1, 100);
    capture.loss(2, 200);
    capture.close();
    let full = capture.full().unwrap();
    let at = capture.at(200).expect("exact boundary is inclusive");
    assert_eq!(full, at);
    assert_eq!(
        at.items
            .iter()
            .map(crate::CausalReplayItem::receive_time_us)
            .collect::<Vec<_>>(),
        vec![0, 100, 200]
    );
    assert_eq!(at.observation_records, 1);
    assert_eq!(at.observation_losses, 1);
}
