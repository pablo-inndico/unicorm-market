//! The chain log keeps every candidate, verdict and trade with the
//! settings fingerprint, and the open position across a restart.
use rusqlite::Connection;
use v2_entry_flow::{Barriers, Candidate, FlowRecord, Resolved, Source, Verdict};
use v2_entry_signals::{Direction, PathOutcome};
use v2_risk_contracts::{MissingReason, RuleId, RuleOutcome, TradeSide, VetoReason};

use crate::{FlowSink, SqliteFlowLog};

const T0: u64 = 20_796 * 86_400_000_000;

pub(crate) fn log(fingerprint: u64) -> SqliteFlowLog {
    let memory = || Connection::open_in_memory().unwrap();
    SqliteFlowLog::over(memory(), memory(), fingerprint).unwrap()
}

pub(crate) fn candidate(verdict: Verdict) -> FlowRecord {
    FlowRecord::Candidate(Box::new(Candidate {
        at_us: T0,
        source: Source::Fusion,
        side: TradeSide::Short,
        mid: 100_000.0,
        spread_bps: 0.2,
        barriers: Some(Barriers {
            target_bps: 21.0,
            stop_bps: 8.0,
            sigma_bps: 3.5,
        }),
        resting_placed: false,
        channel: None,
        reward_risk: Some(0.93),
        figures: None,
        assessment: None,
        advantage: None,
        verdict,
        settings_fingerprint: 77,
    }))
}

#[test]
fn every_record_is_kept_with_its_verdict_its_rules_and_the_settings_fingerprint() {
    let mut log = log(u64::MAX - 1);
    let vetoed = Verdict::Vetoed(vec![
        (
            RuleId::Spread,
            RuleOutcome::Veto {
                reason: VetoReason::SpreadAboveLimit,
            },
        ),
        (
            RuleId::NetUtility,
            RuleOutcome::NotEvaluated {
                reason: MissingReason::UtilityUnknown,
            },
        ),
    ]);
    log.append(&candidate(vetoed)).unwrap();
    let mut with_resting_order = candidate(Verdict::Opened);
    let FlowRecord::Candidate(placed) = &mut with_resting_order else {
        unreachable!()
    };
    placed.resting_placed = true;
    log.append(&with_resting_order).unwrap();
    let timeout = PathOutcome::Timeout { return_bps: -3.5 };
    let resolved = Resolved {
        source: Source::Clock,
        side: Direction::Up,
        opened_at_us: T0 + 1,
        resolved_at_us: T0 + 11,
        outcome: timeout,
    };
    log.append(&FlowRecord::Resolved(resolved)).unwrap();
    let rows = log.rows().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .all(|row| row.settings_fingerprint == u64::MAX - 1)
    );
    let (veto, opened, path) = (&rows[0], &rows[1], &rows[2]);
    assert_eq!(
        (veto.kind.as_str(), veto.source.as_str(), veto.side.as_str()),
        ("candidate", "fusion", "short")
    );
    assert_eq!(
        (veto.verdict.as_str(), veto.rules.as_str()),
        ("Vetoed", "Spread,NetUtility")
    );
    assert_eq!(
        veto.detail,
        "mid=100000;spread_bps=0.2;target_bps=21;stop_bps=8;sigma_bps=3.5;taker_placed=1;resting_placed=0;route_net_reward_risk=0.93"
    );
    assert!(
        opened
            .detail
            .split(';')
            .any(|field| field == "resting_placed=1")
    );
    assert_eq!(
        (opened.verdict.as_str(), opened.rules.as_str(), opened.at_us),
        ("Opened", "", T0)
    );
    assert_eq!(
        (path.kind.as_str(), path.source.as_str(), path.side.as_str()),
        ("resolved", "clock", "long")
    );
    assert_eq!(
        (path.verdict.as_str(), path.detail.as_str()),
        ("Timeout", "return_bps=-3.5")
    );
}

#[test]
fn a_rebound_resting_at_the_touch_keeps_its_channel_role_entry_and_moment() {
    let mut log = log(9);
    let mut resting = candidate(Verdict::Resting);
    let FlowRecord::Candidate(placed) = &mut resting else {
        unreachable!()
    };
    placed.channel = Some(v2_entry_flow::ChannelTag {
        role: v2_entry_flow::ChannelRole::Rebound,
        hot: false,
        entry: v2_risk_contracts::LegLiquidity::Maker,
    });
    log.append(&resting).unwrap();
    log.append(&candidate(Verdict::NotFilled)).unwrap();
    let rows = log.rows().unwrap();
    assert_eq!(rows[0].verdict, "Resting");
    let detail = &rows[0].detail;
    assert!(
        detail.contains(";channel=rebound;entry=maker;hot=0;"),
        "{detail}"
    );
    assert_eq!(rows[1].verdict, "NotFilled");
    assert!(!rows[1].detail.contains("channel="));
}

#[test]
fn the_blind_gap_of_a_resumed_position_is_kept_with_its_length() {
    let mut log = log(9);
    let resumed = v2_entry_flow::Resumption {
        at_us: T0 + 95_000_000,
        last_seen_us: T0 + 500_000,
        blind_us: 94_500_000,
    };
    log.append(&FlowRecord::Resumed(resumed)).unwrap();
    let rows = log.rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].at_us, rows[0].kind.as_str()),
        (T0 + 95_000_000, "resumed")
    );
    let detail = format!("last_seen_us={};blind_us=94500000", T0 + 500_000);
    assert_eq!(rows[0].detail, detail);
    assert_eq!(rows[0].settings_fingerprint, 9);
}

#[test]
fn the_resting_variant_of_a_candidate_is_kept_filled_or_not() {
    use v2_entry_flow::{PassiveOrder, PassiveResolved};
    let mut log = log(11);
    let order = PassiveOrder {
        source: Source::Fusion,
        side: Direction::Down,
        placed_at_us: T0 + 7,
        limit_price: 100_000.5,
        target_bps: 30.0,
        stop_bps: 12.5,
    };
    let unfilled = PassiveResolved {
        order,
        resolved_at_us: T0 + 17,
        filled_at_us: None,
        outcome: None,
    };
    let filled = PassiveResolved {
        filled_at_us: Some(T0 + 9),
        outcome: Some(PathOutcome::Target),
        ..unfilled
    };
    log.append(&FlowRecord::Passive(unfilled)).unwrap();
    log.append(&FlowRecord::Passive(filled)).unwrap();
    log.append(&FlowRecord::Passive(PassiveResolved {
        outcome: Some(PathOutcome::Censored),
        ..unfilled
    }))
    .unwrap();
    let rows = log.rows().unwrap();
    assert_eq!(rows[2].verdict, "Censored");
    for row in &rows {
        assert_eq!(row.at_us, T0 + 7);
        assert_eq!(
            (row.kind.as_str(), row.source.as_str(), row.side.as_str()),
            ("passive", "fusion", "short")
        );
    }
    assert_eq!(
        (rows[0].verdict.as_str(), rows[0].detail.as_str()),
        (
            "NotFilled",
            "limit_price=100000.5;target_bps=30;stop_bps=12.5"
        )
    );
    let detail = format!(
        "limit_price=100000.5;target_bps=30;stop_bps=12.5;filled_at_us={}",
        T0 + 9
    );
    assert_eq!(
        (rows[1].verdict.as_str(), rows[1].detail.as_str()),
        ("Target", detail.as_str())
    );
}

#[test]
fn a_chain_log_in_progress_is_read_beside_its_writer_without_writing_anything() {
    let name = format!("flow-read-only-{}.sqlite", std::process::id());
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    // A file that is not there is refused and not created.
    assert!(SqliteFlowLog::read_rows(&path).is_err());
    assert!(!path.exists());
    let mut writer = SqliteFlowLog::open(&path, 7).unwrap();
    // More rows than one step of the reader takes.
    for _ in 0..1_200 {
        writer.append(&candidate(Verdict::NoBarriers)).unwrap();
    }
    let rows = SqliteFlowLog::read_rows(&path).unwrap();
    assert_eq!(rows.len(), 1_200);
    assert_eq!(rows, writer.rows().unwrap());
    assert_eq!(
        (rows[0].kind.as_str(), rows[0].settings_fingerprint),
        ("candidate", 7)
    );
    // The writer goes on afterwards.
    writer.append(&candidate(Verdict::Opened)).unwrap();
    assert_eq!(SqliteFlowLog::read_rows(&path).unwrap().len(), 1_201);
    drop(writer);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn scoped_run_never_recovers_a_foreign_or_unattributable_slot() {
    let mut new = log(7);
    new.claim_scope("btc-7").unwrap();
    new.claim_scope("btc-7").unwrap();
    assert!(new.claim_scope("eth-7").is_err());
    let mut legacy = log(7);
    legacy.append(&candidate(Verdict::Observed)).unwrap();
    assert!(legacy.claim_scope("btc-7").is_err());
    assert_eq!(legacy.rows().unwrap().len(), 1);
}

#[test]
fn audit_row_carries_each_planned_barrier_cost_from_the_same_figures() {
    use v2_execution_economics::compute_figures;
    use v2_risk_contracts::{DepthImpact, ImpactQuery, ImpactSource, LegLiquidity};
    struct Sweep;
    impl ImpactSource for Sweep {
        fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
            DepthImpact::Available { quote: 0.04 }
        }
    }

    let mut terms = v2_risk_simulation::reference_terms();
    terms.origin_spread_bps = Some(1.2);
    terms.origin_midpoint = 100_000.;
    terms.legs.entry = LegLiquidity::Taker;
    terms.fees.taker_bps = 6.;
    terms.fees.maker_bps = 1.;
    let figures = compute_figures(&terms, &Sweep).unwrap();
    let mut record = candidate(Verdict::RewardRiskTooLow);
    let FlowRecord::Candidate(c) = &mut record else {
        unreachable!()
    };
    c.figures = Some(figures);
    c.reward_risk = Some(figures.target.net_quote / -figures.stop.net_quote);
    let mut log = log(77);
    log.append(&record).unwrap();
    let row = log.rows().unwrap().pop().unwrap();
    for (route, cost) in [("target", figures.target), ("stop", figures.stop)] {
        for (key, value) in [
            ("gross_quote", cost.gross_quote),
            ("entry_fee_quote", cost.entry_fee_quote),
            ("exit_fee_quote", cost.exit_fee_quote),
            ("half_spread_quote", cost.half_spread_quote),
            ("impact_quote", cost.impact_quote),
            ("funding_quote", cost.funding_quote),
            ("net_quote", cost.net_quote),
        ] {
            let expected = format!("{route}_{key}={value}");
            assert!(
                row.detail.split(';').any(|field| field == expected),
                "{expected} in {}",
                row.detail
            );
        }
    }
}
