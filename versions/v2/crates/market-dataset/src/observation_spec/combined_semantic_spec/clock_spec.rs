use super::*;
use crate::{OpenInterestRecordContext, RecordedInputContext};

fn context(at: u64) -> RecordedInputContext {
    RecordedInputContext {
        recorded_at_us: at,
        point: None,
        rpi: None,
        quality_application: None,
    }
}

#[test]
fn strict_reference_refuses_future_recording_without_rewriting_input_clocks() {
    let mut c = Capture::new();
    c.close();
    let plain = reference(&c);
    let row = plain.clone().with_input_context(context(120));
    let error = crate::replay_reference_records_at(std::slice::from_ref(&row), 119)
        .expect_err("recording evidence is after the assessment");
    assert!(error.reason.contains("assessment"));
    assert_eq!(row.observation, plain.observation);
    assert!(
        crate::replay_reference_records_at(&[plain], 119)
            .unwrap()
            .is_some()
    );
}

#[test]
fn reference_full_capture_uses_recording_clock_but_legacy_none_is_unchanged() {
    let mut c = Capture::new();
    c.close();
    let plain = reference(&c);
    assert_eq!(
        crate::replay_reference_records(std::slice::from_ref(&plain))
            .unwrap()
            .unwrap()
            .published_at_us,
        110
    );
    let row = plain.with_input_context(context(120));
    assert_eq!(
        crate::replay_reference_records(&[row])
            .unwrap()
            .unwrap()
            .published_at_us,
        120
    );
}

pub(super) fn oi_rows(c: &Capture) -> Vec<ObservationRecord> {
    oi_rows_at(c, 0)
}

fn oi_rows_at(c: &Capture, delay_us: u64) -> Vec<ObservationRecord> {
    let policy = OpenInterestPolicy {
        freshness_us: c.settings.candidate().open_interest_freshness_us,
        max_join_skew_us: c.settings.candidate().max_cross_source_skew_us,
        metric_window_us: c.settings.candidate().open_interest_poll_us,
    };
    let mut reducer = OpenInterestReducer::new(policy).unwrap();
    [(1, 100, 10.0), (2, 110, 11.0)]
        .into_iter()
        .map(|(n, at, value)| {
            let mut input = observation(&c.settings, ObservationFamily::CurrentOpenInterest, n, at);
            input.header.sample.source.route = SourceRoute::CurrentOpenInterest;
            input.payload = ObservationPayload::CurrentOpenInterest {
                open_interest_base: value,
                requested_cadence_us: policy.metric_window_us,
                observed_cadence_us: None,
                rate_limited: false,
            };
            let outcome = reducer.apply(input, at + delay_us);
            assert_eq!(
                outcome,
                v2_market_observation::OpenInterestApplyOutcome::Applied
            );
            let snapshot = reducer.snapshot();
            ObservationRecord::with_open_interest(
                input,
                [snapshot.relative_change, snapshot.marked_quote_amount],
                OpenInterestRecordContext {
                    outcome,
                    freshness_us: policy.freshness_us,
                    max_join_skew_us: policy.max_join_skew_us,
                    metric_window_us: policy.metric_window_us,
                    relative_inputs: snapshot.relative_inputs,
                    marked_inputs: snapshot.marked_inputs,
                },
            )
            .with_input_context(context((118 + n).max(at + delay_us + 1)))
        })
        .collect()
}

#[test]
fn delayed_oi_uses_recorded_assessment_without_substituting_receive_or_recording_time() {
    let mut c = Capture::new();
    c.close();
    let rows = oi_rows_at(&c, 20);
    assert_eq!(rows[1].metrics[1].observed_at_us, 130);
    assert_eq!(rows[1].observation.header.sample.receive_time_us, 110);
    assert_eq!(rows[1].input_context.as_ref().unwrap().recorded_at_us, 131);
    let value = crate::replay_open_interest_records_at(&rows, 131)
        .unwrap()
        .unwrap();
    assert_eq!(value.relative_change.value, Some(0.1));
    assert_eq!(value.current.unwrap().identity.receive_time_us, 110);
    assert_eq!(value.marked_quote_amount.observed_at_us, 131);
}

#[test]
fn standalone_oi_asof_refuses_future_recording_and_preserves_legacy_none() {
    let mut c = Capture::new();
    c.close();
    let rows = oi_rows(&c);
    let plain = rows
        .iter()
        .cloned()
        .map(|mut row| {
            row.input_context = None;
            row
        })
        .collect::<Vec<_>>();
    assert!(
        crate::replay_open_interest_records_at(&plain, 119)
            .unwrap()
            .is_some()
    );
    let error =
        crate::replay_open_interest_records_at(&rows, 119).expect_err("recorded at120 is future");
    assert!(error.first_divergent_input.ends_with("input/recorded-at"));
    let plain = rows
        .into_iter()
        .map(|mut row| {
            row.input_context = None;
            row
        })
        .collect::<Vec<_>>();
    assert!(
        crate::replay_open_interest_records_at(&plain, 119)
            .unwrap()
            .is_some()
    );
}

#[test]
fn standalone_oi_full_capture_includes_recording_clock_in_final_assessment() {
    let mut c = Capture::new();
    c.close();
    let rows = oi_rows(&c);
    assert_eq!(
        crate::replay_open_interest_records(&rows)
            .unwrap()
            .unwrap()
            .marked_quote_amount
            .observed_at_us,
        120
    );
    assert_eq!(rows[1].observation.header.sample.receive_time_us, 110);
}
