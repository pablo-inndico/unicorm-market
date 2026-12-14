//! Explicit source-side test publisher; production admission is never replaced.
use super::status_publication::capture_control::{RecorderCaptureLink, RecorderPublication};
use std::{
    ops::Deref,
    sync::{Arc, Mutex, RwLock},
};
use v2_market_dataset::DatasetRecorderStatus;
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone)]
pub(crate) struct CaptureFixture {
    owner: Arc<Mutex<RecorderPublication>>,
    metadata: Arc<RwLock<DatasetRecorderStatus>>,
}

#[test]
fn fixture_reader_retains_an_owned_source_but_close_revokes_and_last_drop_releases_it() {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut snapshot = crate::evidence_recorder::empty_recorder_status();
    snapshot.source_revision = settings.revision();
    snapshot.source_fingerprint = settings.fingerprint();
    snapshot.capture_run_id = "fixture-lease".into();
    let source = CaptureFixture::new(&settings, Arc::new(RwLock::new(snapshot)));
    let weak = Arc::downgrade(&source.owner);
    let link = source.link();
    let retained = source.clone();
    drop(source);
    assert_eq!(link.with_ready(&settings, |_| true), Ok(true));
    retained.close();
    drop(retained);
    assert!(link.with_ready(&settings, |_| ()).is_err());
    assert!(weak.upgrade().is_some());
    drop(link);
    assert!(
        weak.upgrade().is_none(),
        "fixture reader formed an ownership cycle"
    );
    println!(
        "CAPTURE_LINK_LAYOUT test_bytes={} production_bytes={} test_only_bytes={}",
        std::mem::size_of::<RecorderCaptureLink>(),
        2 * std::mem::size_of::<Arc<()>>(),
        std::mem::size_of::<Option<Arc<Mutex<RecorderPublication>>>>()
    );
}
impl Deref for CaptureFixture {
    type Target = Arc<RwLock<DatasetRecorderStatus>>;
    fn deref(&self) -> &Self::Target {
        &self.metadata
    }
}
impl CaptureFixture {
    pub(crate) fn new(
        settings: &SharedSettingsSnapshot,
        metadata: Arc<RwLock<DatasetRecorderStatus>>,
    ) -> Self {
        let fixture = Self {
            owner: Arc::new(Mutex::new(RecorderPublication::new(metadata.clone()))),
            metadata,
        };
        fixture.refresh(settings);
        fixture
    }
    pub(crate) fn link(&self) -> RecorderCaptureLink {
        self.owner
            .lock()
            .unwrap()
            .link_for_fixture(self.owner.clone())
    }
    pub(crate) fn metadata(&self) -> Arc<RwLock<DatasetRecorderStatus>> {
        self.metadata.clone()
    }
    pub(crate) fn close(&self) {
        self.owner.lock().unwrap_or_else(|e| e.into_inner()).close();
    }
    /// The caller must release every raw metadata guard before publication.
    pub(crate) fn refresh(&self, settings: &SharedSettingsSnapshot) {
        self.update(settings, |_| {});
    }
    pub(crate) fn replace(
        &self,
        settings: &SharedSettingsSnapshot,
        snapshot: DatasetRecorderStatus,
    ) {
        self.update(settings, |value| *value = snapshot);
    }
    pub(crate) fn set_capture(&self, settings: &SharedSettingsSnapshot, id: &str) {
        self.update(settings, |value| value.capture_run_id = id.to_owned());
    }
    pub(crate) fn update(
        &self,
        settings: &SharedSettingsSnapshot,
        change: impl FnOnce(&mut DatasetRecorderStatus),
    ) {
        let owner = self.owner.lock().unwrap();
        owner.begin_prepare(settings, None);
        let mut snapshot = self.metadata.read().unwrap().clone();
        change(&mut snapshot);
        assert!(owner.prepared(settings));
        owner.publish(Some(settings.clone()), snapshot);
    }
    pub(crate) fn with_control_write<T>(&self, operation: impl FnOnce() -> T) -> T {
        self.owner
            .lock()
            .unwrap()
            .with_control_write_for_test(operation)
    }
}
