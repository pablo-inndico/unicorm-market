use super::*;
use crate::observation::{CausalOiReplay, HistoricalReplayAudit, replay_causal_oi};
#[path = "oi_causal_fixture.rs"]
mod fixture;
use fixture::*;

#[test]
fn selected_inputs_reproduce_actual_applications_despite_cross_family_receive_inversion() {
    let c = Capture::new();
    let (rows, owner) = fixture(&c);
    assert!(
        crate::replay_open_interest_records(&rows).is_err(),
        "legacy receive order differs from owner order"
    );
    let result = replay_causal_oi(
        &rows,
        HistoricalReplayAudit::default(),
        135,
        false,
        &c.settings,
    )
    .unwrap();
    let CausalOiReplay::Verified {
        snapshot: Some(snapshot),
        terminal_known: true,
    } = result
    else {
        panic!("complete selected order")
    };
    assert_eq!(*snapshot, owner.snapshot());
    assert_eq!(snapshot.marked_quote_amount.value, Some(2400.0));
    assert_eq!(
        snapshot
            .marked_inputs
            .unwrap()
            .mark
            .unwrap()
            .source
            .source_generation,
        7
    );
    assert_eq!(
        snapshot.current.unwrap().identity.source.source_generation,
        3
    );
}
#[test]
fn unselected_retired_mark_never_resurrects_an_older_generation() {
    let c = Capture::new();
    let (mut rows, owner) = fixture(&c);
    rows.insert(2, mark(&c, 6, 999, 129, 50.0));
    let result = replay_causal_oi(
        &rows,
        HistoricalReplayAudit::default(),
        135,
        false,
        &c.settings,
    )
    .unwrap();
    let CausalOiReplay::Verified {
        snapshot: Some(snapshot),
        terminal_known: true,
    } = result
    else {
        panic!("retired mark is harmless")
    };
    assert_eq!(*snapshot, owner.snapshot());
}
#[test]
fn selected_regressed_mark_is_a_causal_contradiction_at_the_current_row() {
    let c = Capture::new();
    let (mut rows, mut owner) = fixture(&c);
    let regressed = mark(&c, 6, 999, 140, 50.0);
    owner.apply(regressed.observation, 140);
    rows.push(regressed);
    rows.push(current(&c, &mut owner, 3, 150));
    let error = replay_causal_oi(
        &rows,
        HistoricalReplayAudit::default(),
        155,
        false,
        &c.settings,
    )
    .unwrap_err();
    assert!(error.error.reason.contains("retired"), "{error:?}");
    assert_eq!(
        error.origin,
        Some(crate::observation::LocalReplayOrigin::Record(5))
    );
}
#[test]
fn missing_context_and_missing_selected_fact_are_explicit_not_guessed() {
    let c = Capture::new();
    let (mut rows, _) = fixture(&c);
    rows.remove(1);
    assert!(matches!(
        replay_causal_oi(
            &rows,
            HistoricalReplayAudit::default(),
            135,
            false,
            &c.settings
        )
        .unwrap(),
        CausalOiReplay::MissingSelectedInput
    ));
    let (mut rows, _) = fixture(&c);
    rows[2].open_interest = None;
    rows[2].metrics = Box::new([]);
    assert!(matches!(
        replay_causal_oi(
            &rows,
            HistoricalReplayAudit::default(),
            135,
            false,
            &c.settings
        )
        .unwrap(),
        CausalOiReplay::MissingContext
    ));
}
#[test]
fn an_eligible_unselected_terminal_mark_keeps_consumption_unknown() {
    let c = Capture::new();
    let (mut rows, _) = fixture(&c);
    rows.push(mark(&c, 7, 900, 140, 300.0));
    let result = replay_causal_oi(
        &rows,
        HistoricalReplayAudit::default(),
        145,
        false,
        &c.settings,
    )
    .unwrap();
    assert!(matches!(
        result,
        CausalOiReplay::Verified {
            terminal_known: false,
            ..
        }
    ));
}
#[test]
fn current_quality_uses_its_recorded_owner_order_and_explicit_refusals() {
    let c = Capture::new();
    let (mut rows, _) = fixture(&c);
    rows.push(quality(&c, 115, 2, true, 140));
    rows.push(quality(&c, 105, 4, true, 145));
    rows.push(quality(&c, 150, 8, false, 151));
    let result = replay_causal_oi(
        &rows,
        HistoricalReplayAudit::default(),
        151,
        false,
        &c.settings,
    )
    .unwrap();
    let CausalOiReplay::Verified {
        snapshot: Some(snapshot),
        ..
    } = result
    else {
        panic!("quality order")
    };
    assert_eq!(snapshot.current_quality.queue_capacity, 4);
}
#[test]
fn numerical_tampering_keeps_the_original_capture_index() {
    let c = Capture::new();
    let (mut rows, _) = fixture(&c);
    rows[3].metrics[0].value = Some(777.0);
    let error = replay_causal_oi(
        &rows,
        HistoricalReplayAudit::default(),
        135,
        false,
        &c.settings,
    )
    .unwrap_err();
    assert_eq!(
        error.origin,
        Some(crate::observation::LocalReplayOrigin::Record(3))
    );
    assert!(error.error.reason.contains("metrics"));
}
#[test]
fn private_reader_preserves_recorded_order_while_public_reader_stays_sorted() {
    let mut c = Capture::new();
    record(&c, quality(&c, 120, 2, true, 140));
    record(&c, quality(&c, 110, 4, true, 145));
    c.close();
    let public = crate::read_observation_family(
        &c.root,
        &c.id,
        c.settings.revision(),
        c.settings.fingerprint(),
        ObservationFamily::CurrentOpenInterest,
    )
    .unwrap();
    let recorded = crate::observation::read_observation_family_recorded(
        &c.root,
        &c.id,
        c.settings.revision(),
        c.settings.fingerprint(),
        ObservationFamily::CurrentOpenInterest,
    )
    .unwrap();
    let clocks = |capture: &crate::ObservationFamilyCapture| {
        capture
            .records
            .iter()
            .map(|r| r.observation.header.sample.receive_time_us)
            .collect::<Vec<_>>()
    };
    assert_eq!(clocks(&public), [110, 120]);
    assert_eq!(clocks(&recorded), [120, 110]);
}
#[test]
fn combined_dispatch_uses_selected_owner_order_and_unknown_tail_is_recorded_only() {
    for tail in [false, true] {
        let mut c = Capture::new();
        let (rows, _) = fixture(&c);
        for row in rows {
            record(&c, row);
        }
        if tail {
            record(&c, mark(&c, 7, 1000, 140, 300.0));
        }
        c.close();
        let result = c.replay(Request::default()).unwrap();
        if tail {
            assert_eq!(
                result.open_interest,
                O::RecordedOnly(L::RecordedAssessmentOnly)
            );
        } else {
            let O::Reconstructed(snapshot) = result.open_interest else {
                panic!("causal current applications")
            };
            assert_eq!(snapshot.marked_quote_amount.value, Some(2400.0));
        }
    }
}

#[test]
fn causal_metrics_compare_signed_zero_bits_without_changing_the_legacy_api() {
    let c = Capture::new();
    let (rows, _) = fixture(&c);
    let mut row = rows[2].clone();
    let ObservationPayload::CurrentOpenInterest {
        open_interest_base, ..
    } = &mut row.observation.payload
    else {
        unreachable!()
    };
    *open_interest_base = 0.0;
    let mut owner = OpenInterestReducer::new(policy(&c)).unwrap();
    owner.apply(rows[0].observation, 100);
    owner.apply(row.observation, 125);
    let snapshot = owner.snapshot();
    row.metrics = Box::new([snapshot.relative_change, snapshot.marked_quote_amount]);
    row.open_interest.as_mut().unwrap().marked_inputs = snapshot.marked_inputs;
    row.metrics[1].value = Some(-0.0);
    let input = [rows[0].clone(), row];
    assert!(
        crate::replay_open_interest_records(&input).is_ok(),
        "legacy equality is preserved"
    );
    let error = replay_causal_oi(
        &input,
        HistoricalReplayAudit::default(),
        125,
        false,
        &c.settings,
    )
    .expect_err("causal proof must compare exact numeric bits");
    assert_eq!(
        error.origin,
        Some(crate::observation::LocalReplayOrigin::Record(1))
    );
}

#[path = "oi_causal_edges_spec.rs"]
mod edges_spec;
