//! Failure-only observer; it never drives workers or changes the readiness predicate.
use super::{Fixture, pump::Counts};
use serde_json::{Value, json};
use v2_market_observation::{ObservationFamily as F, ObservationSnapshot};

pub(super) struct FailureReport<E: FnOnce()> {
    emit: Option<E>,
}
impl<E: FnOnce()> FailureReport<E> {
    pub(super) fn new(emit: E) -> Self {
        Self { emit: Some(emit) }
    }
}
impl<E: FnOnce()> Drop for FailureReport<E> {
    fn drop(&mut self) {
        if std::thread::panicking()
            && let Some(emit) = self.emit.take()
        {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(emit));
        }
    }
}

fn receipt_rows(s: Option<&ObservationSnapshot>, c: &Counts, rpi: Option<u64>) -> Value {
    let expected = c.expected();
    let mut rows = Vec::with_capacity(12);
    let mut add = |label: String, expected: u64, observed: Option<u64>| {
        rows.push(
            json!({"field":label,"expected":expected,"observed":observed,
            "matched":observed.map(|n|n==expected)}),
        );
    };
    for family in [
        F::ExecutedTrade,
        F::ReferencePrice,
        F::ForcedLiquidation,
        F::CurrentOpenInterest,
        F::FundingPolicy,
        F::ProviderBasis,
    ] {
        let actual = s
            .and_then(|s| s.families.iter().find(|r| r.family == family))
            .map(|r| r.observed);
        add(
            format!("{family:?}.observed"),
            expected[usize::from(family.code() - 1)],
            actual,
        );
    }
    for (label, actual) in [
        (
            "F1.reported_receipts",
            s.and_then(|s| s.global_account.map(|r| r.reported_receipts)),
        ),
        (
            "F2.reported_receipts",
            s.and_then(|s| s.top_account.as_ref().map(|r| r.raw.reported_receipts)),
        ),
        (
            "F3.reported_receipts",
            s.and_then(|s| s.top_position.as_ref().map(|r| r.raw.reported_receipts)),
        ),
    ] {
        add(label.into(), c.samples + 1, actual);
    }
    let history = s.and_then(|s| s.open_interest.map(|r| r.history));
    add(
        "history.received_rows".into(),
        c.samples,
        history.map(|h| h.received_rows),
    );
    add(
        "history.persisted_rows".into(),
        c.samples,
        history.map(|h| h.persisted_rows),
    );
    add("RPI.apply_ordinal".into(), c.rpi + 1, rpi);
    Value::Array(rows)
}

pub(super) fn report(f: &Fixture, c: &Counts) {
    use crate::observation_pipeline::{
        linked_recorder::blocked_spec, rpi_depth_status::RpiDepthStateCacheRead,
    };
    let s = f.pipeline.snapshot();
    let now = crate::now_us();
    let published = s.as_ref().map(|s| s.published_at_us);
    let (rpi_state, rpi_ordinal, rpi_generation) = match f.pipeline.rpi_supervisor.try_snapshot() {
        RpiDepthStateCacheRead::Ready(Some(r)) => (
            "OBSERVED",
            r.book.as_ref().map(|b| b.apply_ordinal),
            Some(r.quality.source_generation),
        ),
        RpiDepthStateCacheRead::Ready(None) => ("UNAVAILABLE", None, None),
        RpiDepthStateCacheRead::Delayed => ("DELAYED", None, None),
    };
    let history = s.as_ref().and_then(|s|s.open_interest.map(|r|r.history)).map(|h|json!({
        "received":h.received_rows,"persisted":h.persisted_rows,"lost":h.lost_rows,
        "duplicate":h.duplicate_rows,"changed_tuple":h.changed_tuple_rows,
        "temporal_regression":h.temporal_regression_rows,"settings_mismatch":h.settings_mismatch_rows,
        "source_dropped":h.source_dropped_rows,"source_queue_depth":h.source_queue_depth,
        "recorder_state":format!("{:?}",h.recorder_state),"availability":format!("{:?}",h.availability)}));
    let native = blocked_spec::try_live_status(F::HistoricalOpenInterest).map(|r| {
        json!({
        "available":r.available,"read_scope":"provisional; unavailable may mean contention",
        "market_records":r.available.then_some(r.market_records),"records":r.available.then_some(r.records),
        "drops":r.available.then_some(r.drops),"lineage_overflow":r.available.then_some(r.lineage_overflow),
        "depth":r.available.then_some(r.depth),"complete":r.available.then_some(r.complete),"last_error":r.last_error})
    });
    let value = json!({"provisional":true,"stage":"receipt_history_wait",
        "sampled_at_us":now,"published_at_us":published,"publication_age_us":published.and_then(|p|now.checked_sub(p)),
        "actual_settings":s.as_ref().map(|s|[s.settings_revision,s.settings_fingerprint]),
        "expected_settings":[f.kernel.settings.revision(),f.kernel.settings.fingerprint()],
        "receipts":receipt_rows(s.as_deref(),c,rpi_ordinal),"history":history,"native_history":native,
        "history_source":f.history.stats(),"rpi_read":rpi_state,"rpi_generation":rpi_generation});
    use std::io::Write;
    let mut out = std::io::stdout();
    let _ = (|| -> std::io::Result<()> {
        out.write_all(b"JOINT_DRAIN_FAILURE ")?;
        serde_json::to_writer(&mut out, &value).map_err(std::io::Error::other)?;
        out.write_all(b"\n")
    })();
}

#[test]
fn failed_wait_emits_once_and_preserves_the_original_panic() {
    let emitted = std::cell::Cell::new(0);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = FailureReport::new(|| emitted.set(emitted.get() + 1));
        panic!("original drain failure");
    }));
    assert_eq!(
        *result.unwrap_err().downcast::<&str>().unwrap(),
        "original drain failure"
    );
    assert_eq!(
        emitted.get(),
        1,
        "failed drain must emit its diagnostic exactly once"
    );
}

#[test]
fn successful_wait_has_no_report_side_effect() {
    let emitted = std::cell::Cell::new(false);
    drop(FailureReport::new(|| emitted.set(true)));
    assert!(!emitted.get());
}

#[test]
fn failed_report_cannot_replace_the_original_panic() {
    let attempted = std::cell::Cell::new(0);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = FailureReport::new(|| {
            attempted.set(attempted.get() + 1);
            panic!("secondary report failure");
        });
        panic!("original drain failure");
    }));
    assert_eq!(attempted.get(), 1);
    assert_eq!(
        result.unwrap_err().downcast_ref::<&str>(),
        Some(&"original drain failure")
    );
}

#[test]
fn missing_and_partial_receipts_remain_unknown_or_exact() {
    let c = Counts {
        trades: 1,
        samples: 1,
        rpi: 3,
        ..Default::default()
    };
    let missing = receipt_rows(None, &c, None);
    assert_eq!(missing.as_array().unwrap().len(), 12);
    assert!(
        missing
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["observed"].is_null() && r["matched"].is_null())
    );
    let mut s = ObservationSnapshot::empty(1, 2, 5);
    s.families = vec![v2_market_observation::FamilySnapshot {
        family: F::ExecutedTrade,
        last_source: None,
        coverage: None,
        generation: 1,
        last_sequence: 1,
        observed: 1,
        lost: 1,
        last_receive_time_us: 5,
        availability: v2_market_observation::ObservationAvailability::Partial,
        limitations: Box::new([]),
        telemetry: Default::default(),
    }]
    .into_boxed_slice();
    let partial = receipt_rows(Some(&s), &c, Some(3));
    assert_eq!(partial[0]["observed"], 1);
    assert_eq!(partial[0]["expected"], 2);
    assert_eq!(partial[0]["matched"], false);
    assert!(partial[1]["observed"].is_null());
    assert_eq!(partial[11]["observed"], 3);
    assert_eq!(partial[11]["expected"], 4);
    assert_eq!(partial[11]["matched"], false);
}
