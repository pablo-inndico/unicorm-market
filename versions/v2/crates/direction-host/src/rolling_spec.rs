//! The measurement over the rolling state: what a sequence of accepted
//! events becomes.
use v2_entry_signals::{Abstention, Direction, HorizonRole, NoTrade};
use v2_runtime_core::{EvidenceSnapshot, MarketEvent, MarketStateSnapshot};

use crate::fixtures::{SECOND, T0, settings, stream};
use crate::{Call, DecisionInput, Measurement, NoCall, RollingState, measure};

/// Replays `seconds` of the steady stream and measures once per second
/// from `from_second` on; the records, oldest first.
pub(crate) fn replay(text: &str, sign: f64, seconds: u64, from_second: u64) -> Vec<Measurement> {
    // Half a basis point per second, the best queue nine to one.
    let events = stream(sign, seconds, 0.000_05, (9.0, 1.0));
    replay_events(text, &events, from_second).0
}

/// Replays `events`; the records and what the state refused.
fn replay_events(
    text: &str,
    events: &[(MarketEvent, MarketStateSnapshot)],
    from_second: u64,
) -> (Vec<Measurement>, crate::Refused) {
    let keys = settings(text);
    let mut state = RollingState::new(&keys);
    let evidence = EvidenceSnapshot::unavailable();
    let (mut records, mut decided) = (Vec::new(), None);
    for (event, market) in events {
        if state.apply(event, market) != crate::Applied::Taken {
            continue;
        }
        let second = (event.exchange_time_us() - T0) / SECOND;
        if second >= from_second && decided != Some(second) {
            decided = Some(second);
            let received = event.received_time_us();
            let input = DecisionInput::freeze_rolling(market, &evidence, &state, received, &keys);
            records.extend(measure(&input, &keys));
        }
    }
    (records, state.refused())
}

#[test]
fn the_record_carries_every_piece_the_host_feeds_under_its_own_name_and_rung() {
    let records = replay("direction.mode = measure", 1.0, 30, 29);
    let record = records.last().unwrap();
    assert_eq!(record.skipped(), &[] as &[&str]);
    // Twenty-five pieces at their own horizon and six on each of four rungs.
    assert_eq!(record.evidence().len(), 25 + 6 * 4);
    let role_of = |name: &str| {
        let found = record.evidence().iter().find(|read| read.piece() == name);
        found.map(|read| read.role())
    };
    assert_eq!(role_of("ofi"), Some(HorizonRole::Timing));
    assert_eq!(role_of("cvd"), Some(HorizonRole::Thesis));
    assert_eq!(role_of("cvd@thesis"), Some(HorizonRole::Thesis));
    assert_eq!(role_of("kalman_trend"), Some(HorizonRole::Timing));
    assert_eq!(
        role_of("kalman_trend@context_long"),
        Some(HorizonRole::Context)
    );
    assert_eq!(
        role_of("oi_delta_regime@context_mid"),
        Some(HorizonRole::Context)
    );
    assert_eq!(role_of("trend@context_short"), Some(HorizonRole::Context));
    let _ = (
        Abstention::WarmingUp,
        Direction::Up,
        NoTrade::NoThesis,
        Call::NoTrade(NoCall::Fusion(NoTrade::NoThesis)),
    );
}

#[test]
fn the_zone_map_is_fed_with_persistence_and_with_what_traded_and_was_liquidated_by_band() {
    use crate::fixtures::{book, depth, liquidation, trade};
    let keys = settings("direction.mode = measure");
    let mut state = RollingState::new(&keys);
    let (bid, ask) = ([(99.98, 2.0), (99.50, 1.0)], [(100.02, 2.0), (100.60, 1.0)]);
    let mut market = book(0, 1, &bid, &ask);
    for second in 0..40_u64 {
        market = book(second * SECOND, second + 1, &bid, &ask);
        state.apply(&depth(second * SECOND, second + 1), &market);
    }
    // A cluster of trades one percent above and a liquidation one below.
    state.apply(&trade(40 * SECOND, 1, true, 101.0, 30.0), &market);
    state.apply(&liquidation(40 * SECOND + 1, 1, false, 99.0, 20.0), &market);
    let evidence = EvidenceSnapshot::unavailable();
    let received = market.last_receive_time_us;
    let input = DecisionInput::freeze_rolling(&market, &evidence, &state, received, &keys);

    let band = |price: f64| {
        let holds = |band: &&v2_entry_signals::PriceBand| {
            band.low_price <= price && price < band.high_price
        };
        *input
            .bands()
            .iter()
            .find(holds)
            .expect("a band holds the price")
    };
    assert_eq!(band(101.0).traded_quote, 3_030.0);
    assert_eq!(band(99.0).liquidated_quote, 1_980.0);
    assert_eq!(
        band(100.60).persistence,
        1.0,
        "the resting ask was there a checkpoint ago"
    );
    // The two clusters are the hottest bands: they are the ceiling and the floor.
    let zones = measure(&input, &keys).unwrap().zones().unwrap();
    let (ceiling, floor) = (zones.ceiling().unwrap(), zones.floor().unwrap());
    assert!((ceiling.distance_bps() - 100.0).abs() < 6.0, "{ceiling:?}");
    assert!((floor.distance_bps() - 100.0).abs() < 6.0, "{floor:?}");
    assert_eq!(ceiling.strength(), 1.0);
}

#[test]
fn before_the_thesis_is_covered_the_answer_is_no_trade_because_it_is_warming_up() {
    let records = replay("direction.mode = measure", 1.0, 170, 0);
    assert_eq!(records.len(), 170);
    for record in &records {
        assert_eq!(
            record.call(),
            Call::NoTrade(NoCall::WarmingUp(HorizonRole::Thesis)),
            "{}",
            (record.instant_us() - T0) / SECOND
        );
        let thesis = record
            .evidence()
            .iter()
            .filter(|read| read.role() == HorizonRole::Thesis);
        assert!(thesis.clone().count() >= 8);
        assert!(
            thesis
                .clone()
                .all(|read| read.abstention() == Some(Abstention::WarmingUp))
        );
    }
    let _ = (Direction::Up, NoTrade::NoThesis);
}

/// The families of `role` that vote for `side` in `record`, filtered by
/// piece name.
fn families(record: &Measurement, role: HorizonRole, side: Direction, name: &str) -> usize {
    let now = record.instant_us();
    let mut seen = Vec::new();
    for read in record.evidence() {
        let counts = read.role() == role && read.piece().contains(name);
        if counts && read.vote_at(now) == Some(side) && !seen.contains(&read.family()) {
            seen.push(read.family());
        }
    }
    seen.len()
}

#[test]
fn a_steady_uptrend_becomes_a_long_with_thesis_and_context_agreeing_and_its_mirror_a_short() {
    let up = replay("direction.mode = measure", 1.0, 21 * 60, 0);
    let down = replay("direction.mode = measure", -1.0, 21 * 60, 0);
    assert_eq!(up.len(), down.len());

    // The mirrored sequence gives the mirrored record at every instant.
    for (ours, theirs) in up.iter().zip(&down) {
        assert_eq!(ours.instant_us(), theirs.instant_us());
        match (ours.call(), theirs.call()) {
            (
                Call::Side {
                    direction,
                    strength,
                },
                Call::Side {
                    direction: other,
                    strength: mirrored,
                },
            ) => {
                assert_eq!((direction, other), (Direction::Up, Direction::Down));
                assert!((strength - mirrored).abs() < 0.02, "{strength} {mirrored}");
            }
            (ours, theirs) => assert_eq!(ours, theirs),
        }
    }

    // The first side is possible once cvd covers its three minutes; the
    // thesis rung of ten minutes then brings several families.
    let first = up
        .iter()
        .position(|record| matches!(record.call(), Call::Side { .. }));
    assert_eq!(first, Some(181));
    let record = &up[605];
    assert!(matches!(
        record.call(),
        Call::Side {
            direction: Direction::Up,
            ..
        }
    ));
    assert!(families(record, HorizonRole::Thesis, Direction::Up, "@thesis") >= 3);
    assert_eq!(
        families(
            record,
            HorizonRole::Context,
            Direction::Up,
            "@context_short"
        ),
        0
    );

    // After twenty minutes the first context rung agrees with the thesis.
    let (long, short) = (up.last().unwrap(), down.last().unwrap());
    assert!(
        matches!(long.call(), Call::Side { direction: Direction::Up, strength } if strength > 0.3)
    );
    assert!(matches!(
        short.call(),
        Call::Side {
            direction: Direction::Down,
            ..
        }
    ));
    assert!(families(long, HorizonRole::Thesis, Direction::Up, "@thesis") >= 3);
    assert!(families(long, HorizonRole::Context, Direction::Up, "@context_short") >= 3);
    assert!(
        families(
            short,
            HorizonRole::Context,
            Direction::Down,
            "@context_short"
        ) >= 3
    );
    assert_eq!(families(long, HorizonRole::Thesis, Direction::Down, ""), 0);
}

#[test]
fn replaying_the_same_events_gives_identical_records() {
    let first = replay("direction.mode = measure", 1.0, 12 * 60, 0);
    let again = replay("direction.mode = measure", 1.0, 12 * 60, 0);
    assert_eq!(first.len(), 12 * 60);
    assert_eq!(first, again);
}

#[test]
fn duplicated_and_out_of_order_events_cannot_change_any_record() {
    use crate::fixtures::trade;
    let clean = stream(1.0, 4 * 60, 0.000_05, (9.0, 1.0));
    let mut dirty = Vec::new();
    for (index, (event, market)) in clean.iter().enumerate() {
        dirty.push((event.clone(), market.clone()));
        // Every event arrives twice.
        dirty.push((event.clone(), market.clone()));
        if index % 50 == 49 {
            let second = (event.exchange_time_us() - T0) / SECOND;
            // A huge sell stamped three seconds ago with a fresh sequence,
            // and an old trade of the provider with its old sequence.
            let fresh = 1_000_000 + index as u64;
            dirty.push((
                trade((second - 3) * SECOND, fresh, false, 50.0, 9_999.0),
                market.clone(),
            ));
            dirty.push((
                trade(second * SECOND + 900_000, 1, false, 50.0, 9_999.0),
                market.clone(),
            ));
        }
    }
    let (expected, none) = replay_events("direction.mode = measure", &clean, 0);
    let (records, refused) = replay_events("direction.mode = measure", &dirty, 0);
    assert_eq!(none, crate::Refused::default());
    assert_eq!(records, expected);
    assert!(matches!(
        records.last().unwrap().call(),
        Call::Side {
            direction: Direction::Up,
            ..
        }
    ));
    let stale = (clean.len() / 50) as u64;
    assert_eq!(refused.late, stale);
    assert!(refused.duplicate >= clean.len() as u64);
}
