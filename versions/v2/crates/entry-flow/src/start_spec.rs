//! The chain exists only when the settings ask for it.
use v2_execution_economics::{BookDepthImpact, BookLevel};
use v2_execution_port::{ExecutionPort, ShadowExecution};
use v2_operation_settings::OperationCandidate;
use v2_risk_contracts::DepthImpact;
use v2_risk_simulation::{EntryView, Session, Tick};

use crate::{Book, FlowRecord, LedgerStart, Resumption, StartError, session_terms, start};

const T0: u64 = 20_796 * 86_400_000_000;

#[test]
fn the_chain_exists_only_when_both_modes_ask_for_it_and_real_is_refused() {
    let with = |text: &str| OperationCandidate::parse(text).unwrap().accept(1).unwrap();
    let started =
        |text: &str| start(with(text), T0, None, &LedgerStart::fresh()).map(|flow| flow.is_some());
    assert_eq!(started(""), Ok(false));
    assert_eq!(started("direction.mode = measure"), Ok(false));
    assert_eq!(started("execution.mode = shadow"), Ok(false));
    assert_eq!(
        started("direction.mode = measure\nexecution.mode = shadow"),
        Ok(true)
    );
    for text in [
        "execution.mode = real",
        "direction.mode = measure\nexecution.mode = real",
    ] {
        let refused = start(with(text), T0, None, &LedgerStart::fresh())
            .err()
            .unwrap();
        assert_eq!(refused, StartError::RealExecutionDisabled);
        assert_eq!(refused.to_string(), "real execution disabled");
    }
}

#[test]
fn the_blind_gap_of_a_resumed_position_is_recorded_once_with_its_length() {
    let text = "direction.mode = measure\nexecution.mode = shadow";
    let keys = OperationCandidate::parse(text).unwrap().accept(1).unwrap();
    let levels = [BookLevel {
        price: 100_000.0,
        quantity: 1_000.0,
    }];
    // A position opened and last saved half a second later.
    let kept = {
        let mut terms = session_terms(&keys.execution);
        (terms.target_distance_bps, terms.stop_distance_bps) = (30.0, 16.0);
        let mut port = ShadowExecution::new(Session::new(terms, T0));
        let view = EntryView {
            side: terms.side,
            midpoint: 100_000.0,
            spread_bps: Some(0.2),
            book_age_us: Some(0),
            book_valid: true,
            impact: &BookDepthImpact {
                bids: &levels,
                asks: &levels,
            },
        };
        assert!(port.open("fusion", &view).is_ok());
        let tick = Tick {
            now_us: T0 + 500_000,
            mark: Some(100_000.0),
            observable: true,
            passive_touch: None,
            spread_bps: Some(0.2),
            exit_impact: DepthImpact::Available { quote: 0.03 },
        };
        assert_eq!(port.observe(&tick), Ok(None));
        port.open_position().unwrap()
    };
    assert_eq!(kept.last_seen_us, T0 + 500_000);
    let ledger = LedgerStart::fresh();
    let mut flow = start(keys.clone(), T0 + 90_000_000, Some(&kept), &ledger)
        .unwrap()
        .unwrap();
    let book = Book {
        mid: 100_000.0,
        spread_bps: 0.2,
        age_us: 0,
        bids: &levels,
        asks: &levels,
    };
    let first = flow.observe(T0 + 95_000_000, Some(&book));
    let resumed = FlowRecord::Resumed(Resumption {
        at_us: T0 + 95_000_000,
        last_seen_us: T0 + 500_000,
        blind_us: 94_500_000,
    });
    assert_eq!(first.first(), Some(&resumed), "{first:?}");
    let again = flow.observe(T0 + 96_000_000, Some(&book));
    assert!(
        !again
            .iter()
            .any(|record| matches!(record, FlowRecord::Resumed(_)))
    );
    // A chain that resumed nothing records no gap.
    let mut plain = start(keys, T0, None, &ledger).unwrap().unwrap();
    assert_eq!(plain.observe(T0 + 1_000_000, Some(&book)), []);
}
