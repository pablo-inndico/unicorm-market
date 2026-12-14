//! A rebound at a channel edge rests a maker limit, goes to Entry Risk at
//! its own price when traded through, and ends as not filled otherwise.
use v2_entry_signals::pieces::ChannelAt;
use v2_entry_signals::{Channel, ChannelReading, ChannelState, Direction, Edges, Hot};
use v2_execution_economics::BookLevel;
use v2_execution_port::{ExecutionPort, ShadowExecution};
use v2_operation_settings::OperationCandidate;
use v2_risk_contracts::LegLiquidity;
use v2_risk_simulation::Session;

use crate::{Book, ChannelRole, EntryFlow, FlowRecord, Instant, Source, Verdict, session_terms};

const T0: u64 = 20_796 * 86_400_000_000;
const SECOND: u64 = 1_000_000;
const DECIDE: u64 = 650;

type Flow = EntryFlow<ShadowExecution>;

fn flow() -> Flow {
    flow_with("barriers.target_cost_multiple = 19")
}

fn flow_with(extra: &str) -> Flow {
    let text = format!(
        "direction.mode = measure\nexecution.mode = shadow\nchannel.enabled = true\n{extra}"
    );
    let keys = OperationCandidate::parse(&text).unwrap().accept(1).unwrap();
    let session = Session::new(session_terms(&keys.execution), T0);
    EntryFlow::over(keys, ShadowExecution::new(session))
}

/// Near the low edge of a 100 bps channel, barely moving.
fn mid(second: u64) -> f64 {
    50_010.0 + 2.0 * (second % 2) as f64
}

fn levels(mid: f64) -> ([BookLevel; 3], [BookLevel; 3]) {
    let half = 0.1 / 10_000.0;
    let level = |price: f64, step: f64| {
        [0.0, 1.0, 2.0].map(|depth| BookLevel {
            price: price + step * depth,
            quantity: 50.0,
        })
    };
    (
        level(mid * (1.0 - half), -1.0),
        level(mid * (1.0 + half), 1.0),
    )
}

fn observe(flow: &mut Flow, second: u64) -> Vec<FlowRecord> {
    let (bids, asks) = levels(mid(second));
    let book = Book {
        mid: mid(second),
        spread_bps: 0.2,
        age_us: 1_000,
        bids: &bids,
        asks: &asks,
    };
    flow.observe(T0 + second * SECOND, Some(&book))
}

fn decide(flow: &mut Flow, hot: Hot) -> Vec<FlowRecord> {
    let edges = Edges {
        low: 50_000.0,
        high: 50_500.0,
    };
    let channel = Channel {
        edges,
        width_bps: 100.0,
        band_bps: 15.0,
        low_touches: 3,
        high_touches: 3,
        lean: None,
        slope: 0.0,
    };
    let reading = ChannelReading {
        state: ChannelState::Intact(channel),
        outer: edges,
        outer_lean: None,
        hot,
    };
    let instant = Instant {
        at_us: T0 + DECIDE * SECOND,
        side: Some(Direction::Up),
        ceiling_bps: None,
        floor_bps: None,
        channel: Some(ChannelAt {
            reading,
            mid: mid(DECIDE),
        }),
        strength: 0.3,
        settings_fingerprint: 0,
        push: None,
        continues: None,
        picture: v2_direction_host::Picture::default(),
        thesis: None,
    };
    let (bids, asks) = levels(mid(DECIDE));
    let book = Book {
        mid: mid(DECIDE),
        spread_bps: 0.2,
        age_us: 1_000,
        bids: &bids,
        asks: &asks,
    };
    flow.decide(&instant, &book)
}

fn fusion(records: &[FlowRecord]) -> Vec<crate::Candidate> {
    records
        .iter()
        .filter_map(|record| match record {
            FlowRecord::Candidate(c) if c.source == Source::Fusion => Some((**c).clone()),
            _ => None,
        })
        .collect()
}

fn warmed(hot: Hot) -> (Flow, crate::Candidate) {
    warmed_with(hot, "barriers.target_cost_multiple = 19")
}

fn warmed_with(hot: Hot, extra: &str) -> (Flow, crate::Candidate) {
    let mut flow = flow_with(extra);
    for second in 0..=DECIDE {
        observe(&mut flow, second);
    }
    let placed = fusion(&decide(&mut flow, hot));
    assert_eq!(placed.len(), 1);
    (flow, placed[0].clone())
}

#[test]
fn a_calm_rebound_rests_a_maker_limit_at_the_touch() {
    let (_, placed) = warmed(Hot::Calm);
    assert_eq!(placed.verdict, Verdict::Resting);
    let tag = placed.channel.unwrap();
    assert_eq!(
        (tag.role, tag.entry, tag.hot),
        (ChannelRole::Rebound, LegLiquidity::Maker, false)
    );
    // The plan is priced as a maker entry: no half spread on the way in.
    let figures = placed.figures.unwrap();
    assert_eq!(figures.target.half_spread_quote, 0.0);
}

#[test]
fn traded_through_the_limit_goes_to_entry_risk_at_the_limit() {
    let (mut flow, placed) = warmed(Hot::Calm);
    let (bids, _) = levels(mid(DECIDE));
    let limit = bids[0].price;
    flow.traded(T0 + (DECIDE + 5) * SECOND, limit - 1.0);
    let ended = fusion(&observe(&mut flow, DECIDE + 6));
    assert_eq!(ended.len(), 1);
    let ended = &ended[0];
    assert_eq!(ended.at_us, T0 + (DECIDE + 6) * SECOND);
    assert_eq!(ended.mid, limit);
    assert!(
        !matches!(ended.verdict, Verdict::Resting | Verdict::NotFilled),
        "{:?}",
        ended.verdict
    );
    assert_eq!(ended.channel, placed.channel);
}

#[test]
fn a_print_at_the_limit_is_no_fill_and_the_limit_ends_after_its_rest_time() {
    let (mut flow, _) = warmed(Hot::Calm);
    let (bids, _) = levels(mid(DECIDE));
    flow.traded(T0 + (DECIDE + 5) * SECOND, bids[0].price);
    let mut ended = Vec::new();
    for second in DECIDE + 1..=DECIDE + 121 {
        ended.extend(fusion(&observe(&mut flow, second)));
    }
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].verdict, Verdict::NotFilled);
    assert_eq!(ended[0].at_us, T0 + (DECIDE + 121) * SECOND);
    // While it rested, a new fusion candidate was busy; now it is free.
    assert!(!flow.port().has_open_position());
}

#[test]
fn in_a_hot_moment_the_candidate_is_no_rebound_and_takes() {
    let (_, placed) = warmed(Hot::Scheduled);
    let tag = placed.channel.unwrap();
    assert_eq!(
        (tag.role, tag.entry, tag.hot),
        (ChannelRole::None, LegLiquidity::Taker, true)
    );
    assert_ne!(placed.verdict, Verdict::Resting);
}

#[test]
fn a_rebound_needs_no_fixed_ratio_only_its_least_net_target() {
    // At the defaults the target is 12 bps against a 22 bps stop: a ratio
    // far below `structure.min_reward_risk_to_open`, yet it rests.
    let (_, placed) = warmed_with(Hot::Calm, "");
    assert!(
        placed.reward_risk.unwrap() < 1.0,
        "{:?}",
        placed.reward_risk
    );
    assert_eq!(placed.verdict, Verdict::Resting);
    // Asked to leave more than its target can, it is not placed.
    let (_, placed) = warmed_with(Hot::Calm, "channel.min_net_target_quote = 100");
    assert_eq!(placed.verdict, Verdict::NetTargetTooSmall);
}

#[test]
fn the_path_of_a_rebound_is_counted_with_the_rebounds() {
    let (mut flow, _) = warmed(Hot::Calm);
    let mut ended = Vec::new();
    for second in DECIDE + 1..=DECIDE + 700 {
        ended.extend(observe(&mut flow, second));
    }
    let sources: Vec<Source> = ended
        .iter()
        .filter_map(|record| match record {
            FlowRecord::Resolved(resolved) => Some(resolved.source),
            _ => None,
        })
        .collect();
    assert!(sources.contains(&Source::Rebound), "{sources:?}");
}
