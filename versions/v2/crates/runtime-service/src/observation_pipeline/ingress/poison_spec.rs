use super::*;

fn poison(ingress: &ObservationIngress, family: ObservationFamily) {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = ingress.partitions[usize::from(family.code() - 1)]
            .telemetry
            .losses
            .lock()
            .unwrap();
        panic!("controlled loss-lane poison");
    }));
    assert!(result.is_err());
}

#[test]
fn poisoned_loss_lane_recovers_owned_bound_work_behind_unbound_prefix() {
    let (root, settings, base) = fixture_with_capacity(3);
    let recorder = Arc::new(
        ObservationRecorderSet::start(
            root.clone(),
            settings.clone(),
            BaseCaptureRunId::new("loss-a").unwrap(),
            4,
            4,
        )
        .unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    let (ingress, _receiver) =
        ObservationIngress::bounded_linked(settings.clone(), Some(base.link()), authority.clone());
    let family = ObservationFamily::ExecutedTrade;
    ingress.record_loss(loss(family, 7));
    authority.publish(Some(recorder.clone()));
    ingress.record_loss(loss(family, 8));
    poison(&ingress, family);
    ingress.record_loss(loss(family, 9));
    let drained = ingress.take_bound_losses();
    assert!(
        !drained.contended,
        "poison owns a recoverable guard; it is not temporary contention"
    );
    assert_eq!(
        drained.items.len(),
        2,
        "post-poison append must retain its original binding"
    );
    assert_eq!(drained.items[0].loss.provider_sequence, 8);
    assert_eq!(drained.items[1].loss.provider_sequence, 9);
    for item in &drained.items {
        assert_eq!(item.binding.id().unwrap().as_str(), "loss-a");
    }
    drop(drained);
    let guard = ingress.partitions[0]
        .telemetry
        .losses
        .lock()
        .err()
        .expect("poison is not cleared")
        .into_inner();
    assert_eq!(
        guard.len(),
        1,
        "unbound prefix stays owned, not discarded or rebound"
    );
    assert_eq!(guard[0].loss.provider_sequence, 7);
    assert!(guard[0].binding.id().is_none());
    drop(guard);
    authority.publish(None);
    assert!(Arc::try_unwrap(recorder).ok().unwrap().close().is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn poisoned_loss_lane_marks_original_overflow_epoch_before_any_owner_sweep() {
    let (root, settings, base) = fixture();
    let a = BaseCaptureRunId::new("loss-a").unwrap();
    let b = BaseCaptureRunId::new("loss-b").unwrap();
    let recorder_a = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), a.clone(), 4, 4).unwrap(),
    );
    let recorder_b = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), b.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    let (ingress, _receiver) =
        ObservationIngress::bounded_linked(settings.clone(), Some(base.link()), authority.clone());
    let family = ObservationFamily::ExecutedTrade;
    // Fill the only slot with unbound evidence: A's subsequent loss can only overflow.
    ingress.record_loss(loss(family, 7));
    poison(&ingress, family);
    authority.publish(Some(recorder_a.clone()));
    ingress.record_loss(loss(family, 8));
    base.set_capture(&settings, b.as_str());
    authority.publish(Some(recorder_b.clone()));
    // No owner loss sweep has happened. Retirement must carry A's quality too.
    assert!(Arc::try_unwrap(recorder_a).ok().unwrap().close().is_err());
    let stored_a = read_observation_family(
        &root,
        &a,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    let marker_a = stored_a
        .incomplete
        .expect("poisoned overflow cannot publish COMPLETE");
    assert_eq!(marker_a.lineage_overflow, 1);
    assert_eq!(marker_a.lost_rows_total, 1);
    assert!(marker_a.losses.is_empty());

    // B is affected as a quality action, not the recipient of A's lost row.
    assert!(persist_ingress_losses(&ingress, Some(&recorder_b)));
    assert!(persist_ingress_losses(&ingress, Some(&recorder_b)));
    authority.publish(None);
    assert!(Arc::try_unwrap(recorder_b).ok().unwrap().close().is_err());
    let stored_b = read_observation_family(
        &root,
        &b,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    let marker_b = stored_b.incomplete.unwrap();
    assert_eq!(marker_b.lost_rows_total, 0);
    assert_eq!(marker_b.lineage_overflow, 0);
    assert!(marker_b.losses.is_empty());
    for capture in [&a, &b] {
        let healthy = read_observation_family(
            &root,
            capture,
            settings.revision(),
            settings.fingerprint(),
            ObservationFamily::ReferencePrice,
        )
        .unwrap();
        assert!(
            healthy.incomplete.is_none(),
            "unrelated reference family must close cleanly"
        );
    }
    let unbound = ingress.partitions[0]
        .telemetry
        .losses
        .lock()
        .err()
        .unwrap()
        .into_inner();
    assert_eq!(unbound.len(), 1);
    assert_eq!(unbound[0].loss.provider_sequence, 7);
    assert!(unbound[0].binding.id().is_none());
    drop(unbound);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn poisoned_loss_lane_is_monotonic_across_generation_and_does_not_poison_its_peer() {
    let (root, settings, base) = fixture();
    let (ingress, _receiver) = ObservationIngress::bounded_linked(
        settings,
        Some(base.link()),
        CaptureBindingAuthority::default(),
    );
    let family = ObservationFamily::ExecutedTrade;
    poison(&ingress, family);
    ingress.record_loss(loss(family, 7));
    let mut next = loss(family, 8);
    next.source_generation = 2;
    ingress.record_loss(next);
    let observed = ingress.snapshot();
    assert!(!observed.family(family).unwrap().authoritative);
    assert!(
        observed
            .family(ObservationFamily::ReferencePrice)
            .unwrap()
            .authoritative
    );
    let drained = ingress.take_bound_losses();
    assert_eq!(drained.poisoned_families, 1 << (family.code() - 1));
    assert!(!drained.contended);
    let lock = ingress.partitions[0]
        .telemetry
        .losses
        .lock()
        .err()
        .unwrap()
        .into_inner();
    let mut next = loss(family, 9);
    next.source_generation = 3;
    ingress.record_loss(next);
    assert!(
        ingress.take_bound_losses().contended,
        "WouldBlock still cannot prove quiescence"
    );
    drop(lock);
    assert!(
        !ingress.snapshot().family(family).unwrap().authoritative,
        "generation reset cannot heal poison"
    );
    assert!(!ingress.take_bound_losses().contended);
    assert!(!root.exists());
}

#[test]
fn poisoned_loss_lane_known_poison_marks_epoch_on_would_block_before_retirement() {
    let (root, settings, base) = fixture();
    let a = BaseCaptureRunId::new("loss-a").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), a.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    let (ingress, _receiver) =
        ObservationIngress::bounded_linked(settings.clone(), Some(base.link()), authority.clone());
    let family = ObservationFamily::ExecutedTrade;
    poison(&ingress, family);
    assert!(!ingress.take_bound_losses().contended); // Establish known poison.
    authority.publish(Some(recorder.clone()));
    let held = ingress.partitions[0]
        .telemetry
        .losses
        .lock()
        .err()
        .unwrap()
        .into_inner();
    ingress.record_loss(loss(family, 8)); // WouldBlock, not a Poisoned guard.
    drop(held);
    authority.publish(None); // No owner sweep after that publication.
    assert!(Arc::try_unwrap(recorder).ok().unwrap().close().is_err());
    let stored = read_observation_family(
        &root,
        &a,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    let marker = stored
        .incomplete
        .expect("known poison must follow the binding on WouldBlock");
    assert_eq!(marker.lost_rows_total, 1);
    assert_eq!(marker.lineage_overflow, 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn poisoned_loss_lane_persists_exact_bound_prefix_without_fabricating_unbound_rows() {
    let (root, settings, base) = fixture_with_capacity(3);
    let a = BaseCaptureRunId::new("loss-a").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), a.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    let (ingress, _receiver) =
        ObservationIngress::bounded_linked(settings.clone(), Some(base.link()), authority.clone());
    let family = ObservationFamily::ExecutedTrade;
    ingress.record_loss(loss(family, 7));
    authority.publish(Some(recorder.clone()));
    ingress.record_loss(loss(family, 8));
    poison(&ingress, family);
    assert!(persist_ingress_losses(&ingress, Some(&recorder)));
    ingress.record_loss(loss(family, 9));
    ingress.close();
    assert!(ingress.publishers_finished());
    assert!(persist_ingress_losses(&ingress, Some(&recorder)));
    authority.publish(None);
    assert!(Arc::try_unwrap(recorder).ok().unwrap().close().is_err());
    let stored = read_observation_family(
        &root,
        &a,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    let marker = stored.incomplete.unwrap();
    assert_eq!(
        marker
            .losses
            .iter()
            .map(|item| item.provider_sequence)
            .collect::<Vec<_>>(),
        vec![8, 9]
    );
    assert_eq!(marker.lost_rows_total, 2);
    assert_eq!(marker.lineage_overflow, 0);
    let retained = ingress.partitions[0]
        .telemetry
        .losses
        .lock()
        .err()
        .unwrap()
        .into_inner();
    assert_eq!(retained.len(), 1);
    assert_eq!(retained[0].loss.provider_sequence, 7);
    assert!(retained[0].binding.id().is_none());
    drop(retained);
    fs::remove_dir_all(root).unwrap();
}
