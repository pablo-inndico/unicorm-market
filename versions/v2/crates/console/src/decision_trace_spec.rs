use v2_direction_host::{LiveRow, LogRecord, ZoneRow};
use v2_execution_store::FlowRow;

use super::{Trace, WINDOW_US};

fn zone(distance_bps: f64) -> ZoneRow {
    ZoneRow {
        distance_bps,
        strength: 1.0,
        held: 1,
        broken: 0,
        absorbed_quote: 0.0,
        depth_ratio: 1.0,
        refill_share: None,
    }
}

fn record(instant_us: u64, mid: Option<f64>) -> LogRecord {
    LogRecord {
        instant_us,
        settings_fingerprint: 7,
        reference_price: mid,
        side: None,
        strength: None,
        reason: "Fusion(NoThesis)".into(),
        ceiling: Some(zone(10.0)),
        floor: None,
        live: LiveRow {
            thesis_net: Some(-0.25),
            context_nets: [Some(0.5), None, None],
            ..LiveRow::default()
        },
        pieces: vec![],
        skipped: vec![],
        pressure: None,
    }
}

fn candidate(at_us: u64, source: &str, detail: &str) -> FlowRow {
    FlowRow {
        at_us,
        kind: "candidate".into(),
        source: source.into(),
        side: "short".into(),
        verdict: "RewardRiskTooLow".into(),
        rules: String::new(),
        settings_fingerprint: 7,
        detail: detail.into(),
    }
}

#[test]
fn the_last_hour_is_drawn_from_the_recorded_mid_zones_and_votes() {
    let newest = WINDOW_US + 120_000_000;
    let records = [
        record(1_000_000, Some(1.0)),
        record(newest - 60_000_000, None),
        record(newest, Some(50_000.0)),
    ];
    let rows = [
        candidate(newest - 60_000_000, "fusion", "mid=49990.5;target_bps=21"),
        candidate(newest - 30_000_000, "clock", "spread_bps=1"),
    ];
    let trace = Trace::new(&records, &rows);
    assert_eq!(
        trace.price,
        vec![(0.0, 50_000.0)],
        "older than an hour and no-mid records are left out"
    );
    assert_eq!(trace.ceiling.len(), 1);
    assert!(
        (trace.ceiling[0].1 - 50_050.0).abs() < 1e-6,
        "10 bps above the recorded mid"
    );
    assert!(trace.floor.is_empty());
    assert_eq!(trace.votes[0], ("thesis", vec![(0.0, -25.0)]));
    assert_eq!(trace.votes[1], ("ctx short", vec![(0.0, 50.0)]));
    assert!(trace.votes[2].1.is_empty());
    assert_eq!(
        trace.marks.len(),
        1,
        "a candidate without a recorded mid is not drawn"
    );
    let mark = &trace.marks[0];
    assert!((mark.minutes + 1.0).abs() < 1e-9 && mark.fusion && mark.short);
    assert_eq!(
        (mark.mid, mark.verdict.as_str()),
        (49_990.5, "RewardRiskTooLow")
    );
}

#[test]
fn no_records_draw_nothing() {
    assert_eq!(Trace::new(&[], &[]), Trace::default());
}

#[test]
fn the_panel_draws_the_charts_on_narrow_and_wide_screens() {
    use crate::decision_board::DecisionBoard;
    use ratatui::{Terminal, backend::TestBackend};
    let newest = WINDOW_US;
    let records = [
        record(newest - 60_000_000, Some(49_990.0)),
        record(newest, Some(50_000.0)),
    ];
    let rows = [candidate(newest, "fusion", "mid=50000")];
    let board = DecisionBoard {
        trace: Trace::new(&records, &rows),
        ..DecisionBoard::default()
    };
    for width in [100, 180] {
        let mut terminal = Terminal::new(TestBackend::new(width, 50)).unwrap();
        terminal
            .draw(|frame| crate::decision_view::draw_decision(frame, frame.area(), Ok(&board)))
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("Last hour"), "width {width}");
        assert!(text.contains("Vote, % of full"), "width {width}");
    }
}

#[test]
fn the_shadow_position_is_marked_where_it_opened_and_closed() {
    let newest = WINDOW_US;
    let records = [record(newest, Some(50_000.0))];
    let row = |at_us, verdict: &str, detail: &str| FlowRow {
        kind: "position".into(),
        source: "supervisor".into(),
        verdict: verdict.into(),
        ..candidate(at_us, "supervisor", detail)
    };
    let rows = [
        row(newest - 120_000_000, "Opened", "mid=50100;stop_bps=40"),
        row(newest - 60_000_000, "Closed", "mid=49950;result_bps=29.9"),
    ];
    let trace = Trace::new(&records, &rows);
    let marks: Vec<_> = trace
        .marks
        .iter()
        .map(|m| (m.position, m.verdict.as_str(), m.mid, m.minutes))
        .collect();
    assert_eq!(
        marks,
        vec![
            (true, "Opened", 50_100.0, -2.0),
            (true, "Closed", 49_950.0, -1.0)
        ]
    );
}
