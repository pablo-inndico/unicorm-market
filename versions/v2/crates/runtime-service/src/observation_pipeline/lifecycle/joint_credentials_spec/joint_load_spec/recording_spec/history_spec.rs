//! Historical receipt counts belong to the dataset-only OI view, never online facts.
use super::{fixture::Fixture, ownership};
use v2_market_observation::ObservationFamily as F;

#[derive(Clone, Copy)]
pub(super) struct Expected {
    pub period_end: u64,
    pub receive: u64,
    pub sequence: u64,
}
pub(super) fn exercise(f: &Fixture) -> [Expected; 3] {
    let before = f.pipeline.snapshot().unwrap().open_interest.unwrap();
    let start = (crate::now_us() / 300_000_000 - 4) * 300_000_000;
    let expected = std::array::from_fn(|i| {
        let receive = crate::now_us();
        let period_end = start + i as u64 * 300_000_000;
        assert!(
            f.history.emit(receive, period_end),
            "controlled history source refused output"
        );
        Expected {
            period_end,
            receive,
            sequence: i as u64 + 1,
        }
    });
    ownership::until(
        "historical inputs consumed and committed by real recorder",
        || {
            f.pipeline
                .snapshot()
                .and_then(|s| s.open_interest)
                .is_some_and(|s| s.history.received_rows == 3 && s.history.persisted_rows == 3)
                && f.history.stats() == [3, 3, 3, 0]
        },
    );
    let after = f.pipeline.snapshot().unwrap().open_interest.unwrap();
    assert_eq!(after.current, before.current);
    assert_eq!(after.relative_inputs, before.relative_inputs);
    assert_eq!(after.marked_inputs, before.marked_inputs);
    assert_eq!(after.relative_change.value, before.relative_change.value);
    assert_eq!(
        after.marked_quote_amount.value,
        before.marked_quote_amount.value
    );
    assert!(after.current.is_some());
    assert_eq!(
        (
            after.history.received_rows,
            after.history.persisted_rows,
            after.history.lost_rows
        ),
        (3, 3, 0)
    );
    assert_eq!(
        (
            after.history.duplicate_rows,
            after.history.changed_tuple_rows,
            after.history.temporal_regression_rows,
            after.history.settings_mismatch_rows
        ),
        (0, 0, 0, 0)
    );
    let snapshot = f.pipeline.snapshot().unwrap();
    let placeholder = snapshot
        .families
        .iter()
        .find(|v| v.family == F::HistoricalOpenInterest)
        .unwrap();
    assert_eq!(
        placeholder.observed, 0,
        "history must not enter generic online state"
    );
    assert!(placeholder.telemetry.fair_service_turns >= 3);
    let owner = f.history_owner.upgrade().unwrap();
    let status = owner.status().unwrap();
    assert!(std::sync::Arc::ptr_eq(
        status.settings.as_ref().unwrap(),
        &f.kernel.settings
    ));
    assert!(
        status.worker.is_none(),
        "controlled fixture cannot certify HTTP worker health"
    );
    assert_eq!(
        f.kernel.state.lock().unwrap().runtime.canonical_revision(),
        8,
        "dataset-only history must not become canonical online input"
    );
    println!(
        "JOINT_HISTORY received=3 persisted=3 source_attempted=3 source_admitted=3 source_dispatched=3 source_refused=0 online_oi_unchanged=true canonical=8 no_http_health_claim=true"
    );
    expected
}
