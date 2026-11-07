use super::*;
use v2_market_observation::{HistoricalRecorderState, LimitationCode, ObservationAvailability};

#[test]
fn recording_off_and_base_absence_count_each_historical_row_without_online_substitution() {
    for recording in [false, true] {
        let mut fixture = Fixture::new(recording);
        fixture.mark(100.0);
        fixture.current(100.0);
        let before = fixture.current(110.0);
        let after = fixture.history(1);
        assert_eq!(
            (after.history.received_rows, after.history.lost_rows),
            (1, 1)
        );
        assert_eq!(after.history.late_rows, 1);
        assert_eq!(after.current, before.current);
        assert_eq!(after.relative_change, before.relative_change);
        assert_eq!(before.marked_quote_amount.value, Some(11000.0));
        // Marked assessment time advances; its inputs and value must not.
        assert_eq!(after.marked_inputs, before.marked_inputs);
        assert_eq!(
            after.marked_quote_amount.value,
            before.marked_quote_amount.value
        );
        assert_eq!(
            after.marked_quote_amount.identity,
            before.marked_quote_amount.identity
        );
        assert_eq!(
            after.marked_quote_amount.availability,
            before.marked_quote_amount.availability
        );
        assert_eq!(
            after.marked_quote_amount.limitations,
            before.marked_quote_amount.limitations
        );
        assert!(
            after.marked_quote_amount.observed_at_us >= before.marked_quote_amount.observed_at_us
        );
        assert_eq!(
            after.history.availability,
            ObservationAvailability::Unavailable
        );
        let reason = if recording {
            LimitationCode::BaseCaptureUnavailable
        } else {
            LimitationCode::RecordingDisabled
        };
        assert!(after.history.limitations.contains(reason));
        fixture.close().unwrap();
    }
}

#[test]
fn an_unbound_old_loss_does_not_migrate_into_later_capture_b() {
    let mut fixture = Fixture::new(true);
    fixture.history(1);
    let old = fixture.take_audit();
    assert!(old.binding.id().is_none());
    fixture.install_recorder("capture-b", false);
    fixture.apply_audit(old);
    let status = fixture
        .recorder()
        .status(ObservationFamily::HistoricalOpenInterest);
    assert_eq!((status.market_records, status.drops), (0, 0));
    let snapshot = fixture.history(2);
    assert_eq!(
        (snapshot.history.received_rows, snapshot.history.lost_rows),
        (2, 1)
    );
    assert_eq!(
        fixture
            .recorder()
            .status(ObservationFamily::HistoricalOpenInterest)
            .drops,
        0
    );
    fixture.close().unwrap();
}

#[test]
fn actual_historical_start_failure_reaches_owner_loss_and_readiness() {
    let mut fixture = Fixture::new(true);
    let cause = fixture.fail_historical_start();
    assert!(!cause.is_empty());
    let snapshot = fixture.history(1);
    assert_eq!(
        (snapshot.history.received_rows, snapshot.history.lost_rows),
        (1, 1)
    );
    assert_eq!(
        snapshot.history.recorder_state,
        HistoricalRecorderState::RecorderStartFailed
    );
    assert!(
        snapshot
            .history
            .limitations
            .contains(LimitationCode::SourceStartFailed)
    );
    assert_eq!(
        snapshot.history.availability,
        ObservationAvailability::Unavailable
    );
    let result = fixture
        .close()
        .expect_err("observed real startup failure must remain a cleanup result");
    assert!(
        result.contains(&cause),
        "first actual failure lost: {result}"
    );
}

#[test]
fn actual_historical_capacity_refusal_keeps_current_owner_and_cache_progressing() {
    let mut fixture = Fixture::new(true);
    fixture.install_with_segment_rows("saturated-history", true, 1);
    for index in 0..32 {
        let snapshot = fixture.history(index);
        assert_eq!(snapshot.history.lost_rows, 0);
    }
    let full = fixture
        .recorder()
        .status(ObservationFamily::HistoricalOpenInterest);
    assert_eq!((full.capacity, full.depth), (32, 32));
    assert_eq!(full.drops, 0);
    let refused = fixture.history(32);
    assert_eq!(
        (refused.history.received_rows, refused.history.lost_rows),
        (33, 1)
    );
    assert_eq!(
        fixture
            .recorder()
            .status(ObservationFamily::HistoricalOpenInterest)
            .drops,
        1
    );
    assert_eq!(
        refused.history.recorder_state,
        HistoricalRecorderState::RecorderSaturated
    );
    assert!(
        refused
            .history
            .limitations
            .contains(LimitationCode::RecorderSaturated)
    );
    fixture.current(100.0);
    let peer = fixture.current(110.0);
    assert_eq!(peer.current.unwrap().open_interest_base, 110.0);
    assert_eq!(peer.relative_change.value, Some(0.1));
    assert_eq!(
        fixture
            .recorder()
            .status(ObservationFamily::HistoricalOpenInterest)
            .depth,
        32
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while fixture
        .recorder()
        .status(ObservationFamily::CurrentOpenInterest)
        .market_records
        < 2
    {
        assert!(
            std::time::Instant::now() < deadline,
            "current native writer did not progress while history was blocked"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(fixture.ordinary_refusals, 0);
    fixture.close().unwrap();
}
