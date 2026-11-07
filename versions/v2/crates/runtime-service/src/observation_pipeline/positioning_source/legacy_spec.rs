//! Characterization of existing legacy policy gating; no production behavior change.
use super::{
    control::{CaptureAuthority, PositioningPlan},
    controller::Controller,
    controller_fixture::FakeFactory,
};
use crate::observation_pipeline::{ingress::ObservationIngress, mapper::ObservationWorkItem};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use v2_market_observation::{
    ObservationPayload, positioning::quality::GlobalAccountQualityKind as K,
};
use v2_runtime_core::{
    FailureCode, SessionState, SettingsPort, SettingsRepository, SettingsSnapshot,
    SharedSettingsSnapshot,
};
// Exact accepted core settings/positioning_fixtures.rs literals; no synthetic hash.
const V7: &str = "V2|7|41|16820635074682633096|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536";
const V8: &str = "V2|8|41|15153840973191529071|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536|0|1|300000000|900000000|30000000|600000000";
struct MemoryRepository {
    snapshot: Mutex<SettingsSnapshot>,
    saves: AtomicUsize,
}
impl MemoryRepository {
    fn new(fixture: &FileFixture) -> Self {
        Self {
            snapshot: Mutex::new(fixture.repository.load_latest().unwrap().unwrap()),
            saves: AtomicUsize::new(0),
        }
    }
}
impl SettingsRepository for MemoryRepository {
    fn load_latest(&self) -> Result<Option<SettingsSnapshot>, FailureCode> {
        Ok(Some(self.snapshot.lock().unwrap().clone()))
    }
    fn save(&self, snapshot: &SettingsSnapshot) -> Result<(), FailureCode> {
        *self.snapshot.lock().unwrap() = snapshot.clone();
        self.saves.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}
struct FileFixture {
    directory: std::path::PathBuf,
    repository: v2_runtime_core::FileSettingsRepository,
}
impl FileFixture {
    fn new(literal: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        assert!(literal.len() <= 16 * 1024);
        let directory = std::env::temp_dir().join(format!(
            "v2-f1-legacy-{}-{}-{}",
            std::process::id(),
            crate::now_us(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.snapshot");
        let fixture = Self {
            directory,
            repository: v2_runtime_core::FileSettingsRepository::new(&path),
        };
        std::fs::write(path, literal).unwrap();
        fixture
    }
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.directory.join("settings.snapshot")).unwrap()
    }
}
impl Drop for FileFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn drain(
    receiver: &mut crate::observation_pipeline::ingress::ObservationReceiver,
) -> Vec<ObservationWorkItem> {
    std::iter::from_fn(|| receiver.try_next()).collect()
}
fn legacy_controller(
    settings: &SharedSettingsSnapshot,
) -> (
    Controller,
    FakeFactory,
    Arc<CaptureAuthority>,
    crate::observation_pipeline::ingress::ObservationReceiver,
) {
    let authority = Arc::new(CaptureAuthority::default());
    let factory = FakeFactory::default();
    let mut controller = Controller::new(Arc::new(factory.clone()), authority.clone());
    let (ingress, receiver) = ObservationIngress::bounded(settings.clone());
    controller.update_target(PositioningPlan::new(
        settings.clone(),
        authority.observe(true),
        Some(ingress),
    ));
    (controller, factory, authority, receiver)
}
fn assert_upgrade_only(
    controller: &mut Controller,
    factory: &FakeFactory,
    settings: &SharedSettingsSnapshot,
    receiver: &mut crate::observation_pipeline::ingress::ObservationReceiver,
) {
    for now in 1000..1010 {
        controller.tick(now);
    }
    assert_eq!(
        factory.counters(),
        (0, 0, 0),
        "legacy policy must never reach source factory/poll"
    );
    let items = drain(receiver);
    assert_eq!(items.len(), 1, "one explicit policy upgrade assessment");
    assert!(Arc::ptr_eq(&items[0].settings, settings));
    assert_eq!(
        items[0].observation.header.sample.source.settings_revision,
        settings.revision()
    );
    assert_eq!(
        items[0]
            .observation
            .header
            .sample
            .source
            .settings_fingerprint,
        settings.fingerprint()
    );
    assert!(
        matches!(items[0].observation.payload,ObservationPayload::GlobalAccountQuality(q) if q.kind==K::PolicyUpgradeRequired)
    );
}
fn assert_new_source(
    controller: &mut Controller,
    factory: &FakeFactory,
    authority: &CaptureAuthority,
    settings: &SharedSettingsSnapshot,
) {
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
    controller.update_target(PositioningPlan::new(
        settings.clone(),
        authority.token(),
        Some(ingress),
    ));
    controller.tick(3000);
    assert_eq!(factory.counters().0, 1);
    let request = factory.emit(3100, 2.5).unwrap();
    for now in 3101..3110 {
        controller.tick(now);
    }
    let items = drain(&mut receiver);
    let facts: Vec<_> = items
        .iter()
        .filter(|i| {
            matches!(
                i.observation.payload,
                ObservationPayload::GlobalAccountRatioDetails(_)
            )
        })
        .collect();
    assert_eq!(facts.len(), 1);
    assert!(Arc::ptr_eq(&facts[0].settings, settings));
    assert_eq!(
        (request.source_revision, request.source_fingerprint),
        (settings.revision(), settings.fingerprint())
    );
    assert_eq!(
        (
            facts[0].observation.header.sample.source.settings_revision,
            facts[0]
                .observation
                .header
                .sample
                .source
                .settings_fingerprint
        ),
        (settings.revision(), settings.fingerprint())
    );
    assert!(Arc::ptr_eq(
        &factory
            .state
            .lock()
            .unwrap()
            .latest
            .as_ref()
            .unwrap()
            .settings,
        settings
    ));
    assert!(controller.stop().complete);
    assert_eq!(factory.counters().1, 1);
}
#[test]
fn file_seeded_legacy7_8_controller_never_starts_or_upgrades_when_capture_is_on() {
    for literal in [V7, V8] {
        let fixture = FileFixture::new(literal);
        let repo = MemoryRepository::new(&fixture);
        let port = SettingsPort::new();
        let old = port.restore(&repo).unwrap().unwrap();
        assert!(
            old.candidate()
                .observation_policy
                .global_account_ratio_sampler
        );
        assert_eq!(fixture.bytes(), literal.as_bytes());
        let (mut controller, factory, _, mut receiver) = legacy_controller(&old);
        assert_upgrade_only(&mut controller, &factory, &old, &mut receiver);
        let opened = port.open_session().unwrap();
        assert!(Arc::ptr_eq(&opened, &old));
        assert!(
            port.apply_persisted(old.candidate().clone(), &repo)
                .is_err()
        );
        for now in 2000..2010 {
            controller.tick(now);
        }
        assert_eq!(factory.counters(), (0, 0, 0));
        assert!(drain(&mut receiver).is_empty());
        assert_eq!(repo.saves.load(Ordering::Relaxed), 0);
        assert_eq!(fixture.bytes(), literal.as_bytes());
        assert_eq!(port.state(), SessionState::Open);
        assert!(Arc::ptr_eq(&old, &port.runtime_snapshot().unwrap()));
    }
}
#[test]
fn file_seeded_closed_apply_upgrades_once_and_only_the_complete_new_arc_starts_source() {
    for literal in [V7, V8] {
        let fixture = FileFixture::new(literal);
        let repo = MemoryRepository::new(&fixture);
        let port = SettingsPort::new();
        let old = port.restore(&repo).unwrap().unwrap();
        let (mut controller, factory, authority, mut receiver) = legacy_controller(&old);
        assert_upgrade_only(&mut controller, &factory, &old, &mut receiver);
        let accepted = port
            .apply_persisted(old.candidate().clone(), &repo)
            .unwrap();
        assert_eq!(accepted.schema_version(), 9);
        assert_eq!(accepted.revision(), old.revision() + 1);
        assert_ne!(accepted.fingerprint(), old.fingerprint());
        assert_eq!(accepted.candidate(), old.candidate());
        assert_eq!(repo.saves.load(Ordering::Relaxed), 1);
        let again = port
            .apply_persisted(accepted.candidate().clone(), &repo)
            .unwrap();
        assert!(Arc::ptr_eq(&again, &accepted));
        assert_eq!(repo.saves.load(Ordering::Relaxed), 1);
        assert_new_source(&mut controller, &factory, &authority, &accepted);
    }
}

#[path = "legacy_file_spec.rs"]
mod file_integration;
