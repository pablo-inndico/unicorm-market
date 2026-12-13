//! The board only maps what the run recorded.
use super::*;
use serde_json::json;
use v2_execution_store::FlowRow;

fn status() -> Value {
    json!({
        "process_started_us": 1_000_000, "written_at_us": 61_000_000,
        "last_event_exchange_us": 60_000_000,
        "routes": [{"route": "spot", "health": "running", "queue_drops": {"depth": 2, "trades": 1}}],
        "direction_records": {"dropped": 0}, "chain": {"records": {"dropped": 1}, "open_position": false},
        "warm_up": {"thesis": "ready", "context": "warming", "timing": "ready", "risk": "ready", "last_call": "no_trade"},
        "live": {"thesis_net": -0.4, "context_nets": [-0.1, 0.2, null], "risk_net": -0.3, "timing_net": 0.2,
                 "long_share": 0.36, "move_state": "continues", "last_no_trade": "Fusion(ThesisContextConflict)",
                 "ceiling": {"distance_bps": 2.9, "held": 14, "broken": 11}}
    })
}

fn row(at_us: u64, kind: &str, source: &str, side: &str, verdict: &str, detail: &str) -> FlowRow {
    FlowRow {
        at_us,
        kind: kind.into(),
        source: source.into(),
        side: side.into(),
        verdict: verdict.into(),
        rules: String::new(),
        settings_fingerprint: 0,
        detail: detail.into(),
    }
}

#[test]
fn the_status_is_shown_as_recorded() {
    let board = DecisionBoard::from_status(Path::new("run"), &status());
    assert_eq!(board.uptime_us, 60_000_000);
    assert_eq!(board.routes, vec![("spot".into(), "running".into(), 3)]);
    assert_eq!(board.dropped, 1);
    assert_eq!(board.last_no_trade, "Fusion(ThesisContextConflict)");
    assert_eq!(board.roles[0].net, Some(-0.4));
    assert_eq!(
        board.roles[3].net, None,
        "a rung without a reading stays empty"
    );
    assert_eq!(board.ceiling.as_ref().map(|zone| zone.held), Some(14));
    assert_eq!(board.floor, None);
}

#[test]
fn records_are_counted_by_their_words_and_a_trade_shows_its_candidate_barriers() {
    let rows = [
        row(1, "candidate", "clock", "long", "ZoneTooClose", "mid=100"),
        row(
            2,
            "candidate",
            "fusion",
            "short",
            "Opened",
            "mid=101;target_bps=12;stop_bps=8;channel=rebound;entry=maker",
        ),
        row(3, "resolved", "fusion", "short", "Target", ""),
        row(4, "resolved", "clock", "long", "Stop", ""),
        row(
            2,
            "trade",
            "fusion",
            "short",
            "Target",
            "quantity=0.01;entry_price=101;exit_price=100.9;cost_quote=0.05;net_quote=0.2;entry=maker",
        ),
    ];
    let board = DecisionBoard::from_status(Path::new("run"), &status()).with_rows(&rows);
    assert_eq!(board.fusion, vec![("Opened".into(), 1)]);
    assert_eq!(board.clock, vec![("ZoneTooClose".into(), 1)]);
    assert_eq!(board.channel, vec![("rebound".into(), 1)]);
    assert_eq!(board.fusion_paths, vec![("Target".into(), 1)]);
    assert_eq!(board.clock_paths, vec![("Stop".into(), 1)]);
    assert_eq!(board.last_mid, Some((101.0, 2)));
    let trade = &board.trades[0];
    assert_eq!((trade.target_bps, trade.stop_bps), (Some(12.0), Some(8.0)));
    assert_eq!((trade.entry_leg.as_str(), trade.net_quote), ("maker", 0.2));
    assert_eq!(board.closed_net_quote, 0.2);
}

#[test]
fn a_folder_without_status_says_why() {
    let error = DecisionBoard::read(Path::new("/nonexistent-run")).unwrap_err();
    assert!(error.starts_with("status.json"), "{error}");
}
