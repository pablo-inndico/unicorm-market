use super::*;
use v2_market_dataset::BaseCaptureRunId;

pub(super) struct ReleaseGuard(pub(super) RecorderTestGate);
impl Drop for ReleaseGuard {
    fn drop(&mut self) {
        self.0.release();
    }
}
impl Fixture {
    pub(crate) fn install_recorder(&mut self, id: &str, blocked: bool) {
        self.install_with_segment_rows(id, blocked, 64);
    }
    pub(crate) fn install_with_segment_rows(
        &mut self,
        id: &str,
        blocked: bool,
        segment_rows: usize,
    ) {
        assert!(
            self.recorder.is_none(),
            "fixture installs at most one live recorder"
        );
        let capture = BaseCaptureRunId::new(id).unwrap();
        let (recorder, release) = if blocked {
            let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
                self.root.clone(),
                self.settings.clone(),
                capture,
                segment_rows,
                2,
                ObservationFamily::HistoricalOpenInterest,
            )
            .unwrap();
            // Own release before any assertion or installation can unwind.
            (recorder, Some(ReleaseGuard(gate)))
        } else {
            (
                ObservationRecorderSet::start(
                    self.root.clone(),
                    self.settings.clone(),
                    capture,
                    segment_rows,
                    2,
                )
                .unwrap(),
                None,
            )
        };
        self.release = release;
        self.recorder = Some(Arc::new(recorder));
        let recorder = self.recorder.as_ref().unwrap();
        assert!(Arc::ptr_eq(recorder.settings_snapshot(), &self.settings));
        assert!(self.authority.publish(Some(recorder.clone())));
        // Explicit fixture publication, not a claim of base-file durability.
        self.base.update(&self.settings, |base| {
            base.source_revision = self.settings.revision();
            base.source_fingerprint = self.settings.fingerprint();
            base.capture_run_id = recorder.base_capture_run_id().as_str().to_owned();
            base.last_error = None;
        });
        self.mode = LinkedRecorderState::Ready;
    }
    pub(crate) fn fail_historical_start(&mut self) -> String {
        let id = BaseCaptureRunId::new("failed-history").unwrap();
        let family_root = ObservationRecorderSet::family_root(
            &self.root,
            self.settings.revision(),
            self.settings.fingerprint(),
            &id,
            ObservationFamily::HistoricalOpenInterest,
        );
        std::fs::create_dir_all(family_root.parent().unwrap()).unwrap();
        std::fs::write(
            &family_root,
            b"fixture blocks historical directory creation",
        )
        .unwrap();
        let failed =
            ObservationRecorderSet::start(self.root.clone(), self.settings.clone(), id, 64, 2)
                .unwrap();
        self.failed = Some(failed);
        self.mode = LinkedRecorderState::RecorderStartFailed;
        let status = self
            .failed
            .as_ref()
            .unwrap()
            .status(ObservationFamily::HistoricalOpenInterest);
        assert!(!status.available);
        status.last_error.expect("actual native startup failure")
    }
}
