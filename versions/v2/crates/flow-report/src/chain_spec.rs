//! The chain section over a small hand-written log.
use v2_execution_store::FlowRow;

use crate::chain_section;

fn row(at_us: u64, kind: &str, source: &str, verdict: &str, rules: &str, detail: &str) -> FlowRow {
    FlowRow {
        at_us,
        kind: kind.to_owned(),
        source: source.to_owned(),
        side: "long".to_owned(),
        verdict: verdict.to_owned(),
        rules: rules.to_owned(),
        settings_fingerprint: 7,
        detail: detail.to_owned(),
    }
}

fn log() -> Vec<FlowRow> {
    let barriers = |ratio: f64| {
        format!("mid=100;spread_bps=0.2;target_bps=30;stop_bps=10;sigma_bps=9;reward_risk={ratio}")
    };
    let trade = "closed_at_us=900;quantity=0.5;entry_price=100000;exit_price=100300;\
                 gross_quote=150;cost_quote=40;net_quote=110;net_bps=22;entry_fee_quote=20;\
                 exit_fee_quote=20;half_spread_quote=0;impact_quote=0";
    vec![
        row(
            100,
            "candidate",
            "fusion",
            "NoDecision",
            "",
            "mid=100;spread_bps=0.2",
        ),
        row(
            200,
            "candidate",
            "fusion",
            "RewardRiskTooLow",
            "",
            &barriers(0.8),
        ),
        row(
            300,
            "candidate",
            "fusion",
            "Vetoed",
            "Spread,NetUtility",
            &barriers(1.6),
        ),
        row(400, "candidate", "fusion", "Opened", "", &barriers(2.5)),
        row(400, "candidate", "clock", "Observed", "", &barriers(1.6)),
        row(200, "resolved", "fusion", "Stop", "", ""),
        row(300, "resolved", "fusion", "Target", "", ""),
        row(400, "resolved", "fusion", "Timeout", "", "return_bps=-4"),
        row(400, "resolved", "clock", "Censored", "", ""),
        row(
            200,
            "passive",
            "fusion",
            "NotFilled",
            "",
            "limit_price=99.9;target_bps=30;stop_bps=10",
        ),
        row(
            300,
            "passive",
            "fusion",
            "Target",
            "",
            "limit_price=99.9;target_bps=30;stop_bps=10;filled_at_us=310",
        ),
        row(400, "trade", "fusion", "Target", "", trade),
    ]
}

#[test]
fn verdicts_and_vetoing_rules_are_counted_per_source() {
    let text = chain_section(&log());
    for line in [
        "fusion  NoDecision        1",
        "fusion  RewardRiskTooLow  1",
        "fusion  Vetoed            1",
        "fusion  Opened            1",
        "clock   Observed          1",
        "Spread      1",
        "NetUtility  1",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

#[test]
fn followed_paths_are_grouped_by_reward_to_risk_band_whatever_the_verdict() {
    let text = chain_section(&log());
    // 0.8 was not opened and still has its path: it reached the stop.
    for line in [
        "fusion  rr<1.0      candidates=1 target=0 stop=1 timeout=0 censored=0 mean_gross_bps=-10.00",
        "fusion  rr1.5-2.0   candidates=1 target=1 stop=0 timeout=0 censored=0 mean_gross_bps=+30.00",
        "fusion  rr>=2.0     candidates=1 target=0 stop=0 timeout=1 censored=0 mean_gross_bps=-4.00",
        "clock   rr1.5-2.0   candidates=1 target=0 stop=0 timeout=0 censored=1 mean_gross_bps=-",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    assert!(!text.contains("rr1.0-1.5"), "{text}");
}

#[test]
fn the_taker_entry_is_set_against_the_resting_one() {
    let text = chain_section(&log());
    for line in [
        "fusion  taker    placement_rows=0 pending_or_unobserved=0 terminal_rows=3 orphan_terminals=0 candidate_placement_unknown=3 target=1 stop=1 timeout=1 censored=0 mean_gross_bps=+5.33",
        "fusion  passive  placement_rows=0 pending_or_unobserved=0 terminal_rows=2 orphan_terminals=0 candidate_placement_unknown=3 observed_fills=1 observed_nonfills=1 target=1 stop=0 timeout=0 censored=0 mean_gross_bps=+30.00",
        "clock   taker    placement_rows=0 pending_or_unobserved=0 terminal_rows=1 orphan_terminals=0 candidate_placement_unknown=1 target=0 stop=0 timeout=0 censored=1 mean_gross_bps=-",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

#[test]
fn closed_trades_are_listed_with_gross_and_net_in_quote_and_basis_points() {
    let text = chain_section(&log());
    let trade = "400  900  long  Target  quantity=0.5 entry=100000 exit=100300 \
                 gross_quote=+150.00 net_quote=+110.00 gross_bps=+30.00 net_bps=+22.00";
    assert!(text.contains(trade), "{text}");
    let total = "trades=1 gross_quote=+150.00 net_quote=+110.00";
    assert!(text.contains(total), "{text}");
    // An empty log says so instead of printing empty tables.
    assert!(chain_section(&[]).contains("no rows"));
}

#[test]
fn historical_and_planned_ratios_form_separate_cohorts_and_only_plans_print_route_costs() {
    let mut rows = log();
    let costs = "target_gross_quote=8;target_entry_fee_quote=0.6;target_exit_fee_quote=0.1;target_half_spread_quote=0.3;target_impact_quote=0.2;target_funding_quote=0;target_net_quote=6.8;stop_gross_quote=-2;stop_entry_fee_quote=0.6;stop_exit_fee_quote=0.5;stop_half_spread_quote=0.6;stop_impact_quote=0.3;stop_funding_quote=0;stop_net_quote=-4";
    rows.push(row(
        500,
        "candidate",
        "fusion",
        "Vetoed",
        "NetUtility",
        &format!("target_bps=30;stop_bps=10;taker_placed=1;resting_placed=1;route_net_reward_risk=1.7;{costs}"),
    ));
    rows.push(row(500, "resolved", "fusion", "Target", "", ""));
    rows.push(row(
        500,
        "passive",
        "fusion",
        "Censored",
        "",
        "target_bps=30;stop_bps=10",
    ));
    let text = chain_section(&rows);
    let net = text
        .split("route-net\n")
        .nth(1)
        .unwrap()
        .split("legacy fee-only\n")
        .next()
        .unwrap();
    assert_eq!(net.matches("candidates=").count(), 1, "{text}");
    assert!(net.contains("candidates=1 target=1"), "{text}");
    let legacy = text
        .split("legacy fee-only\n")
        .nth(1)
        .unwrap()
        .split("\n--")
        .next()
        .unwrap();
    assert_eq!(legacy.matches("candidates=1").count(), 4, "{text}");
    assert!(
        text.contains(
            "passive  placement_rows=1 pending_or_unobserved=0 terminal_rows=3 orphan_terminals=0 candidate_placement_unknown=3 observed_fills=1 observed_nonfills=1 target=1 stop=0 timeout=0 censored=1 mean_gross_bps=+30.00"
        ),
        "{text}"
    );
    for line in [
        "500 fusion long route_net_reward_risk=1.7",
        "target gross_quote=8 entry_fee_quote=0.6 exit_fee_quote=0.1 half_spread_quote=0.3 impact_quote=0.2 funding_quote=0 net_quote=6.8",
        "stop gross_quote=-2 entry_fee_quote=0.6 exit_fee_quote=0.5 half_spread_quote=0.6 impact_quote=0.3 funding_quote=0 net_quote=-4",
        "entry_fee_quote=20 exit_fee_quote=20 half_spread_quote=0 impact_quote=0",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

#[test]
fn long_and_short_paths_at_the_same_instant_keep_their_own_barriers_and_outcomes() {
    let mut rows = vec![
        row(
            100,
            "candidate",
            "fusion",
            "RewardRiskTooLow",
            "",
            "target_bps=16;stop_bps=8;route_net_reward_risk=1",
        ),
        row(
            100,
            "candidate",
            "fusion",
            "Vetoed",
            "NetUtility",
            "target_bps=50;stop_bps=9;route_net_reward_risk=2",
        ),
        row(100, "resolved", "fusion", "Stop", "", ""),
        row(100, "resolved", "fusion", "Target", "", ""),
    ];
    rows[1].side = "short".into();
    rows[3].side = "short".into();
    let text = chain_section(&rows);
    for line in [
        "rr1.0-1.5   candidates=1 target=0 stop=1 timeout=0 censored=0 mean_gross_bps=-8.00",
        "rr>=2.0     candidates=1 target=1 stop=0 timeout=0 censored=0 mean_gross_bps=+50.00",
        "mean_gross_bps=+21.00",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

#[test]
fn bounded_page_separates_placements_without_a_terminal_from_orphan_outcomes() {
    let rows = vec![
        row(
            1,
            "candidate",
            "fusion",
            "Observed",
            "",
            "target_bps=20;stop_bps=10;taker_placed=1;resting_placed=1",
        ),
        row(
            2,
            "candidate",
            "fusion",
            "Vetoed",
            "",
            "target_bps=20;stop_bps=10;taker_placed=1;resting_placed=0",
        ),
        row(
            3,
            "candidate",
            "fusion",
            "Observed",
            "",
            "target_bps=20;stop_bps=10",
        ),
        row(1, "resolved", "fusion", "Target", "", ""),
        row(0, "resolved", "fusion", "Stop", "", ""),
        row(
            0,
            "passive",
            "fusion",
            "Target",
            "",
            "target_bps=15;stop_bps=5;filled_at_us=1",
        ),
        row(
            3,
            "passive",
            "fusion",
            "NotFilled",
            "",
            "target_bps=20;stop_bps=10",
        ),
    ];
    let text = chain_section(&rows);
    for expected in [
        "taker    placement_rows=2 pending_or_unobserved=1 terminal_rows=2 orphan_terminals=1 candidate_placement_unknown=1",
        "passive  placement_rows=1 pending_or_unobserved=1 terminal_rows=2 orphan_terminals=1 candidate_placement_unknown=1 observed_fills=1 observed_nonfills=1",
        "target=1 stop=1 timeout=0 censored=0 mean_gross_bps=+20.00 gross_samples=1",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}
