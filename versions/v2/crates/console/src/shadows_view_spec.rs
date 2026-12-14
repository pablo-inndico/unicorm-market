use ratatui::Terminal;
use ratatui::backend::TestBackend;
use v2_execution_store::FlowRow;

use super::{draw_shadows, shadows};
use crate::decision_board::DecisionBoard;

fn row(at_us: u64, side: &str, verdict: &str, detail: &str) -> FlowRow {
    FlowRow {
        at_us,
        kind: "position".into(),
        source: "supervisor".into(),
        side: side.into(),
        verdict: verdict.into(),
        rules: String::new(),
        settings_fingerprint: 7,
        detail: detail.into(),
    }
}

fn rows() -> Vec<FlowRow> {
    vec![
        row(
            60_000_000,
            "long",
            "Opened",
            "mid=100;stop_bps=30;notional_quote=5000",
        ),
        row(
            240_000_000,
            "long",
            "Closed",
            "mid=101;entry_mid=100;opened_at_us=60000000;held_s=180;result_bps=30;\
             reason=absorbed;best_bps=32;worst_bps=-2;notional_quote=5000;cost_bps=10;\
             net_bps=20;net_quote=10;gross_quote=15;cost_quote=5",
        ),
        row(
            400_000_000,
            "short",
            "Opened",
            "mid=101;stop_bps=30;notional_quote=5000",
        ),
    ]
}

#[test]
fn closed_positions_carry_their_recorded_net_and_the_open_one_comes_last() {
    let table = shadows(&rows());
    assert_eq!(table.len(), 2);
    assert_eq!(table[0].net_quote, Some(10.0));
    assert_eq!(table[0].reason, "absorbed");
    assert_eq!(table[0].closed_at_us, Some(240_000_000));
    assert_eq!(
        (table[1].side.as_str(), table[1].reason.as_str()),
        ("short", "open")
    );
}

#[test]
fn the_panel_lists_them_with_the_total() {
    let board = DecisionBoard {
        shadows: shadows(&rows()),
        ..DecisionBoard::default()
    };
    let mut terminal = Terminal::new(TestBackend::new(160, 12)).expect("terminal");
    terminal
        .draw(|frame| draw_shadows(frame, frame.area(), Ok(&board)))
        .expect("draw");
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(text.contains("wall ahead absorbed"), "{text}");
    assert!(text.contains("+10.00"), "{text}");
    assert!(text.contains("still open"), "{text}");
    assert!(text.contains("won 1"), "{text}");
}

#[test]
fn an_exposure_position_lists_its_changes_and_why_it_opened() {
    let rows = vec![
        row(
            60_000_000,
            "short",
            "Opened",
            "mid=100;after_quote=25;conviction=-0.4;rank=0.93;trigger=conviction;z_thesis=-2.5;z_floor=-1.1",
        ),
        row(
            100_000_000,
            "short",
            "Added",
            "mid=99.9;before_quote=25;after_quote=75;conviction=-0.5;rank=0.97",
        ),
        row(
            160_000_000,
            "short",
            "Closed",
            "mid=99.5;entry_mid=99.93;opened_at_us=60000000;notional_quote=75;net_quote=0.25;gross_quote=0.29;cost_quote=0.04;reason=conviction_turned;conviction=0.01;rank=0.1;z_thesis=0.3",
        ),
    ];
    let table = shadows(&rows);
    assert_eq!(table.len(), 1);
    assert!(
        table[0]
            .why_opened
            .contains("strongest: thesis -2.5, floor -1.1"),
        "{}",
        table[0].why_opened
    );
    assert!(
        table[0].why_closed.contains("added 25→75 $"),
        "{}",
        table[0].why_closed
    );
    assert!(
        table[0].why_closed.contains("evidence turned"),
        "{}",
        table[0].why_closed
    );
}
