#![cfg(test)]
use crate::test_support::{FEES, NO_IMPACT, close};
use crate::{PositionCostLedger, Reconciliation, exit_cost, reconcile};
use v2_risk_contracts::{CostUnavailable, ExitLeg, FeeProfileSource, FeeSchedule, LegLiquidity};

fn taker(quantity: f64, price: f64) -> ExitLeg {
    ExitLeg {
        quantity,
        reference_price: price,
        liquidity: LegLiquidity::Taker,
        spread_bps: Some(0.01),
        impact: NO_IMPACT,
    }
}

#[test]
fn entry_fee_is_charged_once_on_the_entry_notional() {
    let ledger = PositionCostLedger::open(FEES, 0.030, 100_000.0, LegLiquidity::Maker).unwrap();
    close(ledger.entry_fee_quote(), 0.60, 1e-12);
    close(ledger.realized_cost_quote(), 0.60, 1e-12);
    assert_eq!(ledger.open_quantity(), 0.030);
}

#[test]
fn hold_or_exit_value_excludes_entry_fee() {
    let expensive = FeeSchedule {
        maker_bps: 5.0,
        taker_bps: 5.0,
        source: FeeProfileSource::SessionConfiguration,
    };
    let cheap_entry =
        PositionCostLedger::open(FEES, 0.030, 100_000.0, LegLiquidity::Maker).unwrap();
    let dear_entry =
        PositionCostLedger::open(expensive, 0.030, 100_000.0, LegLiquidity::Taker).unwrap();
    assert!(dear_entry.entry_fee_quote() > cheap_entry.entry_fee_quote());
    let exit = exit_cost(&taker(0.030, 100_050.0), &FEES).unwrap();
    let value = cheap_entry.remaining_net_value(2.0, &exit, 0.25);
    close(value, 2.0 - exit.total_quote() - 0.25, 1e-12);
    assert_eq!(value, dear_entry.remaining_net_value(2.0, &exit, 0.25));
}

#[test]
fn partial_exit_fees_sum_to_full_exit_fee() {
    let full = exit_cost(&taker(0.030, 100_100.0), &FEES).unwrap();
    let mut ledger = PositionCostLedger::open(FEES, 0.030, 100_000.0, LegLiquidity::Maker).unwrap();
    let mut sum = 0.0;
    for part in [0.010, 0.013, 0.007] {
        sum += ledger
            .record_exit(&taker(part, 100_100.0))
            .unwrap()
            .total_quote();
    }
    close(sum, full.total_quote(), 1e-12);
    close(ledger.exit_fee_quote(), full.fee_quote, 1e-12);
    close(ledger.open_quantity(), 0.0, 1e-12);
    close(
        ledger.realized_cost_quote(),
        0.60 + full.total_quote(),
        1e-12,
    );
}

#[test]
fn partial_exits_pay_on_their_own_notional() {
    let mut ledger = PositionCostLedger::open(FEES, 0.030, 100_000.0, LegLiquidity::Maker).unwrap();
    let first = ledger.record_exit(&taker(0.010, 100_300.0)).unwrap();
    let second = ledger.record_exit(&taker(0.020, 99_840.0)).unwrap();
    close(first.fee_quote, 0.0005 * 0.010 * 100_300.0, 1e-12);
    close(second.fee_quote, 0.0005 * 0.020 * 99_840.0, 1e-12);
}

#[test]
fn exit_larger_than_open_quantity_is_rejected_and_changes_nothing() {
    let mut ledger = PositionCostLedger::open(FEES, 0.030, 100_000.0, LegLiquidity::Maker).unwrap();
    let before = ledger;
    assert_eq!(
        ledger.record_exit(&taker(0.031, 100_000.0)),
        Err(CostUnavailable::InvalidQuantity)
    );
    assert_eq!(ledger, before);
}

#[test]
fn reconciliation_tolerates_small_differences_and_flags_the_v1_defect() {
    // Tolerance: the larger of 0.1 bps of notional and 0.01 quote.
    assert_eq!(
        reconcile(2.0991, 2.1050, 3_000.0),
        Reconciliation::WithinTolerance
    );
    assert_eq!(
        reconcile(2.0991, 2.1281, 3_000.0),
        Reconciliation::WithinTolerance
    );
    match reconcile(12.00, 0.50, 200.0) {
        Reconciliation::Diverged { excess_quote } => close(excess_quote, 11.50 - 0.01, 1e-9),
        other => panic!("V1 12 USD versus 0.50 must diverge, got {other:?}"),
    }
    assert!(matches!(
        reconcile(1.0, f64::NAN, 100.0),
        Reconciliation::Diverged { .. }
    ));
}
