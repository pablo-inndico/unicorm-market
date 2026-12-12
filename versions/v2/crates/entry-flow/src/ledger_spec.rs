//! A restart cannot reset a breaker, and an untrusted ledger keeps the
//! flow closed.
use v2_execution_economics::{BookDepthImpact, BookLevel};
use v2_execution_port::{Answer, ExecutionPort, Offer, ShadowExecution};
use v2_operation_settings::OperationCandidate;
use v2_risk_contracts::{NetUtilityInput, PlanFigures, RuleId, TradeSide};
use v2_risk_simulation::{EntryView, HoldPolicy, UtilitySource};

use crate::ledger::{LedgerClose, LedgerRejection, LedgerStart, hold_policy, session};
use crate::terms::Placement;
use crate::{entry_policy, plan_terms};

const T0: u64 = 20_796 * 86_400_000_000;
const HOUR: u64 = 3_600_000_000;

struct Utility;
impl UtilitySource for Utility {
    fn net_utility(&self, _figures: &PlanFigures) -> Option<NetUtilityInput> {
        Some(NetUtilityInput {
            expected_bps: 5.0,
            uncertainty_bps: 1.0,
        })
    }
}

/// The rules that veto a good candidate at `now_us` after `ledger`.
fn vetoes(now_us: u64, ledger: &LedgerStart) -> Vec<RuleId> {
    let settings = OperationCandidate::default().accept(1).unwrap();
    let mut port = ShadowExecution::new(session(&settings, now_us, ledger));
    let levels = [BookLevel {
        price: 100_000.0,
        quantity: 1_000.0,
    }];
    let view = EntryView {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: Some(0.2),
        book_age_us: Some(0),
        book_valid: true,
        impact: &BookDepthImpact {
            bids: &levels,
            asks: &levels,
        },
    };
    let placement = Placement {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: 0.2,
        target_bps: 30.0,
        stop_bps: 16.0,
    };
    let offer = Offer {
        name: "fusion",
        now_us,
        view: &view,
        utility: &Utility,
        policy: &entry_policy(&settings.execution),
        terms: plan_terms(&settings.execution, &placement),
    };
    match port.open_under(&offer).unwrap() {
        Answer::Opened => Vec::new(),
        Answer::Vetoed(rules) => rules.into_iter().map(|(rule, _)| rule).collect(),
    }
}

fn stop(closed_at_us: u64, net_quote: f64) -> LedgerClose {
    LedgerClose {
        closed_at_us,
        net_quote,
        by_stop: true,
    }
}

#[test]
fn a_tripped_breaker_is_still_tripped_after_a_restart() {
    let now = T0 + 12 * HOUR;
    assert_eq!(vetoes(now, &LedgerStart::Restored(Vec::new())), []);
    // Three stops today: the daily breaker, before and after a restart.
    let today = [
        stop(T0 + HOUR, -1.0),
        stop(T0 + 2 * HOUR, -1.0),
        stop(T0 + 3 * HOUR, -1.0),
    ];
    assert_eq!(
        vetoes(now, &LedgerStart::Restored(today.to_vec())),
        [RuleId::DailyBreaker]
    );
    // Two stops do not trip it, and yesterday's three are yesterday's.
    assert_eq!(vetoes(now, &LedgerStart::Restored(today[..2].to_vec())), []);
    let yesterday = today.map(|close| stop(close.closed_at_us - 24 * HOUR, -1.0));
    assert_eq!(vetoes(now, &LedgerStart::Restored(yesterday.to_vec())), []);
    // A loss of fifteen percent of the margin this week latches the week.
    let heavy = [LedgerClose {
        closed_at_us: T0 - 20 * HOUR,
        net_quote: -46.0,
        by_stop: false,
    }];
    assert_eq!(
        vetoes(now, &LedgerStart::Restored(heavy.to_vec())),
        [RuleId::WeeklyBreaker]
    );
}

#[test]
fn a_ledger_that_cannot_be_trusted_keeps_the_flow_closed_and_says_why() {
    for reason in [LedgerRejection::ForeignSettings, LedgerRejection::Corrupt] {
        let blocked = vetoes(T0 + HOUR, &LedgerStart::Rejected(reason));
        assert_eq!(
            blocked,
            [RuleId::DailyBreaker, RuleId::WeeklyBreaker],
            "{reason}"
        );
    }
    let foreign = LedgerRejection::ForeignSettings.to_string();
    assert_eq!(foreign, "limit ledger written under other settings");
    assert_eq!(LedgerRejection::Corrupt.to_string(), "limit ledger corrupt");
}

#[test]
fn the_holding_horizon_has_one_source_and_its_default_is_the_old_literal() {
    let default = OperationCandidate::default().accept(1).unwrap();
    assert_eq!(hold_policy(&default), HoldPolicy::REFERENCE);
    let text = "barriers.horizon_secs = 900\nexecution.protection_confirmation_us = 3000000";
    let other = OperationCandidate::parse(text).unwrap().accept(1).unwrap();
    let expected = HoldPolicy {
        horizon_us: 900_000_000,
        confirmation_deadline_us: 3_000_000,
    };
    assert_eq!(hold_policy(&other), expected);
    let restored = LedgerStart::Restored(Vec::new());
    assert_eq!(session(&other, T0, &restored).hold, expected);
}
