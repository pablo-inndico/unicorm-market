use super::*;

#[test]
fn public_combined_captures_stay_sorted_while_oi_uses_private_recorded_order() {
    let mut c = Capture::new();
    record(&c, quality(&c, 120, 2, true, 140));
    record(&c, quality(&c, 110, 4, true, 145));
    c.close();
    let result = c.replay(Request::default()).unwrap();
    let capture = &result
        .captures
        .iter()
        .find(|(f, _)| *f == ObservationFamily::CurrentOpenInterest)
        .unwrap()
        .1;
    assert_eq!(
        capture
            .records
            .iter()
            .map(|r| r.observation.header.sample.receive_time_us)
            .collect::<Vec<_>>(),
        [110, 120]
    );
    let O::Reconstructed(oi) = result.open_interest else {
        panic!("known quality order without current OI")
    };
    assert_eq!(oi.current_quality.queue_capacity, 4);
}
#[test]
fn rejected_cold_prefix_and_missing_control_clock_stay_unknown() {
    use v2_market_observation::OpenInterestApplyOutcome as Apply;
    for outcome in [
        Apply::RejectedOrder,
        Apply::RejectedGeneration,
        Apply::RejectedIdentity,
    ] {
        let c = Capture::new();
        let (rows, _) = fixture(&c);
        let mut row = rows[2].clone();
        row.metrics = Box::new([]);
        let context = row.open_interest.as_mut().unwrap();
        context.outcome = outcome;
        context.relative_inputs = None;
        context.marked_inputs = None;
        let result = replay_causal_oi(
            &[row],
            HistoricalReplayAudit::default(),
            125,
            false,
            &c.settings,
        )
        .unwrap();
        if outcome == Apply::RejectedIdentity {
            assert!(matches!(result, CausalOiReplay::MissingContext));
        } else {
            assert!(matches!(result, CausalOiReplay::MissingSelectedInput));
        }
    }
}
#[test]
fn ambiguous_unselected_retired_marks_do_not_poison_independent_oi() {
    for selected in [false, true] {
        let c = Capture::new();
        let (mut rows, owner) = fixture(&c);
        let original = if selected {
            rows[0].clone()
        } else {
            mark(&c, 6, 999, 129, 50.0)
        };
        let mut changed = original.clone();
        if let ObservationPayload::ReferencePrice { mark_price, .. } =
            &mut changed.observation.payload
        {
            *mark_price += 1.0;
        }
        rows.insert(2, original);
        rows.insert(3, changed);
        let result = replay_causal_oi(
            &rows,
            HistoricalReplayAudit::default(),
            135,
            false,
            &c.settings,
        )
        .unwrap();
        if selected {
            assert!(matches!(result, CausalOiReplay::MissingSelectedInput));
        } else {
            let CausalOiReplay::Verified {
                snapshot: Some(oi),
                terminal_known: true,
            } = result
            else {
                panic!("unselected retired ambiguity")
            };
            assert_eq!(*oi, owner.snapshot());
        }
    }
}
#[test]
fn reducer_policy_failure_does_not_inherit_the_last_planned_row() {
    let c = Capture::new();
    let (mut rows, _) = fixture(&c);
    rows[2].open_interest.as_mut().unwrap().freshness_us = 0;
    let error = replay_causal_oi(
        &rows,
        HistoricalReplayAudit::default(),
        135,
        false,
        &c.settings,
    )
    .unwrap_err();
    assert_eq!(error.error.first_divergent_input, "open-interest/policy");
    assert_eq!(error.origin, None, "policy setup is structural");
}
