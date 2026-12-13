//! The text of one row of the chain log per kind of record.
use std::fmt::Write as _;
use v2_entry_flow::{Candidate, PassiveResolved, Resolved, Resumption, Source, Verdict};
use v2_entry_signals::{Direction, PathOutcome};
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::TradeReport;

/// Instant, kind, source, side, verdict, rules and detail of a row.
pub(crate) type Row = (
    u64,
    &'static str,
    &'static str,
    &'static str,
    String,
    String,
    String,
);

const fn source_word(source: Source) -> &'static str {
    match source {
        Source::Fusion => "fusion",
        Source::Clock => "clock",
        Source::Rebound => "rebound",
    }
}

const fn direction_word(side: Direction) -> &'static str {
    match side {
        Direction::Up => "long",
        Direction::Down => "short",
    }
}

fn outcome_words(outcome: PathOutcome) -> (&'static str, String) {
    match outcome {
        PathOutcome::Timeout { return_bps } => ("Timeout", format!("return_bps={return_bps}")),
        PathOutcome::Target => ("Target", String::new()),
        PathOutcome::Stop => ("Stop", String::new()),
        PathOutcome::Censored => ("Censored", String::new()),
    }
}

const fn side_word(side: TradeSide) -> &'static str {
    match side {
        TradeSide::Long => "long",
        TradeSide::Short => "short",
    }
}

pub(crate) fn candidate(candidate: &Candidate) -> Row {
    let (verdict, rules) = match &candidate.verdict {
        Verdict::Vetoed(rules) => {
            let names: Vec<String> = rules.iter().map(|(rule, _)| format!("{rule:?}")).collect();
            ("Vetoed".to_owned(), names.join(","))
        }
        Verdict::Refused(error) => (format!("Refused({error:?})"), String::new()),
        other => (format!("{other:?}"), String::new()),
    };
    let mut detail = format!("mid={};spread_bps={}", candidate.mid, candidate.spread_bps);
    if let Some(barriers) = candidate.barriers {
        let _ = write!(
            detail,
            ";target_bps={};stop_bps={};sigma_bps={};taker_placed=1;resting_placed={}",
            barriers.target_bps,
            barriers.stop_bps,
            barriers.sigma_bps,
            u8::from(candidate.resting_placed)
        );
    }
    if let Some(tag) = candidate.channel {
        let entry = match tag.entry {
            v2_risk_contracts::LegLiquidity::Maker => "maker",
            v2_risk_contracts::LegLiquidity::Taker => "taker",
        };
        let _ = write!(
            detail,
            ";channel={};entry={entry};hot={}",
            tag.role.word(),
            u8::from(tag.hot)
        );
    }
    if let Some(ratio) = candidate.reward_risk {
        detail += &format!(";route_net_reward_risk={ratio}");
    }
    if let Some(figures) = candidate.figures {
        let _ = write!(
            detail,
            ";quantity={};notional_quote={}",
            figures.quantity, figures.entry_notional_quote
        );
        for (name, route) in [("target", figures.target), ("stop", figures.stop)] {
            let _ = write!(
                detail,
                ";{name}_gross_quote={};{name}_entry_fee_quote={};{name}_exit_fee_quote={};{name}_half_spread_quote={};{name}_impact_quote={};{name}_funding_quote={};{name}_net_quote={}",
                route.gross_quote,
                route.entry_fee_quote,
                route.exit_fee_quote,
                route.half_spread_quote,
                route.impact_quote,
                route.funding_quote,
                route.net_quote
            );
        }
    }
    if let Some(assessment) = candidate.assessment {
        let (p, u) = (assessment.probabilities, assessment.utility);
        detail += &format!(
            ";p_target={};p_stop={};p_timeout={};samples={};expected_bps={};uncertainty_bps={}",
            p.target, p.stop, p.timeout, assessment.samples, u.expected_bps, u.uncertainty_bps
        );
    }
    if let Some(advantage) = candidate.advantage {
        detail += &format!(
            ";control_expected_bps={};advantage_bps={};advantage_uncertainty_bps={}",
            advantage.control_expected_bps, advantage.advantage_bps, advantage.uncertainty_bps
        );
    }
    let (source, side) = (source_word(candidate.source), side_word(candidate.side));
    (
        candidate.at_us,
        "candidate",
        source,
        side,
        verdict,
        rules,
        detail,
    )
}

pub(crate) fn resolved(resolved: &Resolved) -> Row {
    let side = direction_word(resolved.side);
    let (verdict, detail) = outcome_words(resolved.outcome);
    let source = source_word(resolved.source);
    (
        resolved.opened_at_us,
        "resolved",
        source,
        side,
        verdict.to_owned(),
        String::new(),
        detail,
    )
}

pub(crate) fn passive(resolved: &PassiveResolved) -> Row {
    let order = &resolved.order;
    let mut detail = format!(
        "limit_price={};target_bps={};stop_bps={}",
        order.limit_price, order.target_bps, order.stop_bps
    );
    let verdict = match (resolved.filled_at_us, resolved.outcome) {
        (Some(filled_at_us), Some(outcome)) => {
            let (verdict, path) = outcome_words(outcome);
            detail.push_str(&format!(";filled_at_us={filled_at_us}"));
            if !path.is_empty() {
                detail.push_str(&format!(";{path}"));
            }
            verdict
        }
        (None, Some(PathOutcome::Censored)) => "Censored",
        _ => "NotFilled",
    };
    (
        order.placed_at_us,
        "passive",
        source_word(order.source),
        direction_word(order.side),
        verdict.to_owned(),
        String::new(),
        detail,
    )
}

pub(crate) fn trade(report: &TradeReport) -> Row {
    let detail = format!(
        "closed_at_us={};quantity={};entry_price={};exit_price={};gross_quote={};cost_quote={};\
         net_quote={};net_bps={};entry_fee_quote={};exit_fee_quote={};half_spread_quote={};\
         impact_quote={};entry={}",
        report.closed_at_us,
        report.quantity,
        report.entry_price,
        report.exit_price,
        report.gross_quote,
        report.cost_quote,
        report.net_quote,
        report.net_bps,
        report.entry_fee_quote,
        report.exit_fee_quote,
        report.half_spread_quote,
        report.impact_quote,
        match report.entry_liquidity {
            v2_risk_contracts::LegLiquidity::Maker => "maker",
            v2_risk_contracts::LegLiquidity::Taker => "taker",
        }
    );
    let verdict = format!("{:?}", report.exit);
    (
        report.opened_at_us,
        "trade",
        "fusion",
        side_word(report.side),
        verdict,
        String::new(),
        detail,
    )
}

pub(crate) fn resumed(resumed: &Resumption) -> Row {
    let detail = format!(
        "last_seen_us={};blind_us={}",
        resumed.last_seen_us, resumed.blind_us
    );
    let none = String::new;
    (
        resumed.at_us,
        "resumed",
        "fusion",
        "",
        none(),
        none(),
        detail,
    )
}
