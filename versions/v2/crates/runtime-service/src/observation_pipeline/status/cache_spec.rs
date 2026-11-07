use super::*;

#[test]
fn seeded_snapshot_is_legitimately_delayed_during_write_contention() {
    let cache = ObservationCache::new();
    let actor = cache.begin_activation(1);
    let value = Arc::new(ObservationSnapshot::empty(7, 99, 10));
    assert!(actor.publish(value.clone()));
    assert!(
        matches!(cache.try_read_for(1), ObservationCacheRead::Ready(Some(ref s)) if Arc::ptr_eq(s, &value))
    );
    cache.with_write_lock(|| {
        assert!(matches!(
            cache.try_read_for(1),
            ObservationCacheRead::Delayed
        ));
        assert!(cache.try_snapshot().is_none());
    });
    assert!(
        matches!(cache.try_read_for(1), ObservationCacheRead::Ready(Some(ref s)) if Arc::ptr_eq(s, &value))
    );
}

#[test]
fn same_settings_reactivation_refuses_old_cached_snapshot_and_old_writer() {
    let cache = ObservationCache::new();
    let first = cache.begin_activation(1);
    let value = Arc::new(ObservationSnapshot::empty(7, 99, 10));
    assert!(first.publish(value.clone()));
    let second = cache.begin_activation(2);
    assert!(matches!(
        cache.try_read_for(2),
        ObservationCacheRead::Delayed
    ));
    assert!(
        !first.publish(value.clone()),
        "old actor restamped itself into a new activation"
    );
    assert!(second.publish(value.clone()));
    assert!(matches!(
        cache.try_read_for(1),
        ObservationCacheRead::Delayed
    ));
    assert!(
        matches!(cache.try_read_for(2), ObservationCacheRead::Ready(Some(snapshot)) if Arc::ptr_eq(&snapshot, &value))
    );
}

#[test]
fn disabled_epoch_invalidates_an_old_live_writer_without_waiting_for_cache_lock() {
    let cache = ObservationCache::new();
    let actor = cache.begin_activation(1);
    let value = Arc::new(ObservationSnapshot::empty(7, 99, 10));
    assert!(actor.publish(value.clone()));
    let disabled = cache.with_write_lock(|| cache.begin_activation(0));
    assert!(!actor.publish(value.clone()));
    assert!(matches!(cache.try_read(), ObservationCacheRead::Delayed));
    assert!(disabled.publish(value));
    assert!(matches!(
        cache.try_read_for(0),
        ObservationCacheRead::Ready(Some(_))
    ));
}

fn metadata(capture: &str) -> HistoricalDatasetMetadata {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut value=HistoricalDatasetMetadata::observe(&settings,None,
        crate::observation_pipeline::linked_recorder_supervisor::LinkedRecorderState::RecorderUnavailable);
    // Controlled metadata tests atomic association, not recorder acquisition.
    value.capture = Some(v2_market_dataset::BaseCaptureRunId::new(capture).unwrap());
    value
}

#[test]
fn snapshot_and_capture_metadata_rotate_as_one_pair_and_contention_keeps_both_old() {
    let cache = ObservationCache::new();
    let writer = cache.begin_activation(1);
    let a = Arc::new(ObservationSnapshot::empty(1, 2, 10));
    let b = Arc::new(ObservationSnapshot::empty(1, 2, 20));
    assert!(writer.publish_with_metadata(a.clone(), Some(metadata("capture-a"))));
    cache.with_read_lock_for_test(|| {
        assert!(!writer.publish_with_metadata(b.clone(), Some(metadata("capture-b"))))
    });
    let ObservationPublicationRead::Ready(Some(pair)) = cache.try_read_publication_for(1) else {
        panic!("original pair")
    };
    assert!(Arc::ptr_eq(&pair.snapshot, &a));
    assert_eq!(
        pair.history_dataset.unwrap().capture.unwrap().as_str(),
        "capture-a"
    );
    assert!(writer.publish_with_metadata(b.clone(), Some(metadata("capture-b"))));
    let ObservationPublicationRead::Ready(Some(pair)) = cache.try_read_publication_for(1) else {
        panic!("new pair")
    };
    assert!(Arc::ptr_eq(&pair.snapshot, &b));
    assert_eq!(
        pair.history_dataset.unwrap().capture.unwrap().as_str(),
        "capture-b"
    );
}

#[test]
fn a_replaced_actor_cannot_republish_its_capture_into_a_new_activation() {
    let cache = ObservationCache::new();
    let old = cache.begin_activation(1);
    let a = Arc::new(ObservationSnapshot::empty(1, 2, 10));
    assert!(old.publish_with_metadata(a.clone(), Some(metadata("capture-a"))));
    let new = cache.begin_activation(2);
    assert!(!old.publish_with_metadata(a.clone(), Some(metadata("capture-a"))));
    assert!(matches!(
        cache.try_read_publication_for(2),
        ObservationPublicationRead::Delayed
    ));
    assert!(new.publish_with_metadata(a.clone(), None));
    let ObservationPublicationRead::Ready(Some(pair)) = cache.try_read_publication_for(2) else {
        panic!("detached pair")
    };
    assert!(Arc::ptr_eq(&pair.snapshot, &a));
    assert!(pair.history_dataset.is_none());
}

#[test]
fn foreign_metadata_rejects_the_whole_composite_even_when_values_and_schema_match() {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let selected = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let other = SettingsPort::new()
        .apply(selected.candidate().clone())
        .unwrap();
    assert_eq!(selected.fingerprint(), other.fingerprint());
    let snapshot = Arc::new(ObservationSnapshot::empty(
        selected.revision(),
        selected.fingerprint(),
        10,
    ));
    let foreign=HistoricalDatasetMetadata::observe(&other,None,
        crate::observation_pipeline::linked_recorder_supervisor::LinkedRecorderState::RecordingDisabled);
    let pair = ObservationPublication {
        snapshot: snapshot.clone(),
        history_dataset: Some(foreign),
    };
    assert!(
        !pair.matches_settings(&selected),
        "must not downgrade to schema2 by ignoring metadata"
    );
    let pair = ObservationPublication {
        snapshot,
        history_dataset: None,
    };
    assert!(
        pair.matches_settings(&selected),
        "genuine legacy publication remains compatible"
    );
}
