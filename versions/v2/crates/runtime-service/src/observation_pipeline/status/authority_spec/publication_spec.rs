use super::*;
#[test]
fn actual_publication_carries_same_pass_qualification() {
    let f = Fixture::new();
    let snapshot = f.publish(R::RecordingDisabled);
    assert!(
        snapshot.publication_qualification.is_some(),
        "actual publication must capture its authority decisions"
    );
}

#[test]
fn captured_gate_masks_match_actual_live_dependency_losses() {
    for mask in 0_u8..8 {
        let f = Fixture::new();
        for (bit, family) in [
            ObservationFamily::ExecutedTrade,
            ObservationFamily::ReferencePrice,
            ObservationFamily::CurrentOpenInterest,
        ]
        .into_iter()
        .enumerate()
        {
            if mask & (1 << bit) != 0 {
                f.saturate(family);
            }
        }
        let snapshot = f.publish(R::RecordingDisabled);
        let q = snapshot.publication_qualification.as_ref().unwrap();
        assert_eq!(q.schema_version, PUBLICATION_QUALIFICATION_SCHEMA);
        assert_eq!(q.data_class, DataClass::QualityMetadata);
        let reference = q.reference.unwrap();
        let oi = q.open_interest.unwrap();
        let rpi = q.executed_trade.unwrap();
        assert_eq!(reference.basis.current, mask & 1 == 0);
        assert_eq!(reference.basis.lost, mask & 1 != 0);
        assert_eq!(reference.premium_current, mask & 2 == 0);
        assert_eq!(oi.relative_current, mask & 4 == 0);
        assert_eq!(oi.marked_current, mask & 6 == 0);
        assert!(!oi.quality_blocked);
        assert_eq!(rpi.trade, reference.basis);
        assert_eq!(rpi.input, f.rpi.latest_fact().map(|x| x.header.sample));
        assert_eq!(rpi.owner_stale, [false; 2]);
        for metric in values(&snapshot) {
            assert_eq!(
                metric.value.is_none(),
                [
                    ObservationFamily::ExecutedTrade,
                    ObservationFamily::ReferencePrice,
                    ObservationFamily::CurrentOpenInterest
                ]
                .into_iter()
                .enumerate()
                .any(|(bit, f)| mask & (1 << bit) != 0 && affected(metric.identity.metric, f))
            );
        }
    }
}
