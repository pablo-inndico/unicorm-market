#![cfg(test)]
use crate::{LimitLedger, ResetRefused};
use v2_risk_contracts::BreakerPolicy;

const DAY_US: u64 = 86_400_000_000;
/// 2026-12-09 (Wednesday) 12:00 UTC.
const WEDNESDAY: u64 = 20_796 * DAY_US + DAY_US / 2;
const POLICY: BreakerPolicy = BreakerPolicy {
    daily_stop_limit: 3,
    daily_loss_fraction: 0.07,
    weekly_loss_fraction: 0.15,
};

#[test]
fn restored_ledger_starts_clean_and_unrestored_starts_flagged() {
    let mut clean = LimitLedger::restored(300.0, WEDNESDAY);
    let snapshot = clean.snapshot(WEDNESDAY);
    assert!(snapshot.restored && !snapshot.weekly_latched && !snapshot.reconciliation_open);
    assert_eq!(
        (
            snapshot.day_stops,
            snapshot.day_realized_quote,
            snapshot.reference_margin_quote
        ),
        (0, 0.0, 300.0)
    );
    let mut unknown = LimitLedger::unrestored(300.0, WEDNESDAY);
    assert!(!unknown.snapshot(WEDNESDAY).restored);
    unknown.operator_confirm_restored();
    assert!(unknown.snapshot(WEDNESDAY).restored);
}

#[test]
fn closes_accumulate_from_fills_and_count_stops() {
    let mut ledger = LimitLedger::restored(300.0, WEDNESDAY);
    ledger.record_close(WEDNESDAY, -6.9, true, &POLICY);
    ledger.record_close(WEDNESDAY + 1, 7.8, false, &POLICY);
    ledger.record_close(WEDNESDAY + 2, -6.9, true, &POLICY);
    let snapshot = ledger.snapshot(WEDNESDAY + 3);
    assert_eq!(snapshot.day_stops, 2);
    assert!((snapshot.day_realized_quote + 6.0).abs() < 1e-9);
    assert!((snapshot.week_realized_quote + 6.0).abs() < 1e-9);
}

#[test]
fn daily_counters_reset_at_the_utc_day_change_and_weekly_survive() {
    let mut ledger = LimitLedger::restored(300.0, WEDNESDAY);
    for _ in 0..3 {
        ledger.record_close(WEDNESDAY, -7.0, true, &POLICY);
    }
    let end_of_day = 20_797 * DAY_US - 1;
    assert_eq!(ledger.snapshot(end_of_day).day_stops, 3);
    let thursday = ledger.snapshot(20_797 * DAY_US);
    assert_eq!((thursday.day_stops, thursday.day_realized_quote), (0, 0.0));
    assert!((thursday.week_realized_quote + 21.0).abs() < 1e-9);
}

#[test]
fn weekly_result_resets_on_iso_monday_but_not_on_sunday() {
    let mut ledger = LimitLedger::restored(300.0, WEDNESDAY);
    ledger.record_close(WEDNESDAY, -10.0, true, &POLICY);
    let sunday = 20_800 * DAY_US + 5; // 2026-12-13
    assert!((ledger.snapshot(sunday).week_realized_quote + 10.0).abs() < 1e-9);
    let monday = 20_801 * DAY_US; // 2026-12-14 00:00 UTC
    assert_eq!(ledger.snapshot(monday).week_realized_quote, 0.0);
}

#[test]
fn weekly_breaker_requires_operator_reset() {
    let mut ledger = LimitLedger::restored(300.0, WEDNESDAY);
    ledger.record_close(WEDNESDAY, -44.99, false, &POLICY);
    assert!(!ledger.snapshot(WEDNESDAY).weekly_latched);
    ledger.record_close(WEDNESDAY, -0.01, false, &POLICY); // exactly -15 % of 300
    assert!(ledger.snapshot(WEDNESDAY).weekly_latched);
    // A new week or a later profit does not close it.
    let next_monday = 20_801 * DAY_US;
    ledger.record_close(next_monday, 100.0, false, &POLICY);
    assert!(ledger.snapshot(next_monday).weekly_latched);
    assert_eq!(
        ledger.operator_reset_weekly(true),
        Err(ResetRefused),
        "session still open"
    );
    assert!(ledger.snapshot(next_monday).weekly_latched);
    assert_eq!(ledger.operator_reset_weekly(false), Ok(()));
    assert!(!ledger.snapshot(next_monday).weekly_latched);
}

#[test]
fn reconciliation_breaker_stays_open_until_the_operator_clears_it() {
    let mut ledger = LimitLedger::restored(300.0, WEDNESDAY);
    ledger.record_reconciliation_divergence();
    assert!(ledger.snapshot(WEDNESDAY + 8 * DAY_US).reconciliation_open);
    ledger.operator_clear_reconciliation();
    assert!(!ledger.snapshot(WEDNESDAY).reconciliation_open);
}
