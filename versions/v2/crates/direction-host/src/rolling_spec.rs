//! The measurement over the rolling state: what a sequence of accepted
//! events becomes.
use v2_entry_signals::HorizonRole;
use v2_runtime_core::{EvidenceSnapshot, MarketEvent, MarketStateSnapshot};

use crate::fixtures::{SECOND, T0, settings, stream};
use crate::{DecisionInput, Measurement, RollingState, measure};

/// Replays `seconds` of the steady stream and measures once per second
/// from `from_second` on; the records, oldest first.
pub(crate) fn replay(text: &str, sign: f64, seconds: u64, from_second: u64) -> Vec<Measurement> {
    // Half a basis point per second, the best queue nine to one.
    let events = stream(sign, seconds, 0.000_05, (9.0, 1.0));
    replay_events(text, &events, from_second).0
}

/// Replays `events`; the records and what the state refused.
pub(crate) fn replay_events(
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
    assert_eq!(role_of("cvd"), Some(HorizonRole::Risk));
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
    let stale = (clean.len() / 50) as u64;
    assert_eq!(refused.late, stale);
    assert!(refused.duplicate >= clean.len() as u64);
}
