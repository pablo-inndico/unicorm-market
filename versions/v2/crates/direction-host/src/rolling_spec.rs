//! The measurement over the rolling state: what a sequence of accepted
//! events becomes.
use v2_entry_signals::{Abstention, Direction, HorizonRole, NoTrade};
use v2_runtime_core::EvidenceSnapshot;

use crate::fixtures::{SECOND, T0, settings, stream};
use crate::{Call, DecisionInput, Measurement, NoCall, RollingState, measure};

/// Replays `seconds` of the steady stream and measures once per second
/// from `from_second` on; the records, oldest first.
pub(crate) fn replay(text: &str, sign: f64, seconds: u64, from_second: u64) -> Vec<Measurement> {
    let keys = settings(text);
    let mut state = RollingState::new(&keys);
    let evidence = EvidenceSnapshot::unavailable();
    let (mut records, mut decided) = (Vec::new(), None);
    // Half a basis point per second, the best queue nine to one.
    for (event, market) in stream(sign, seconds, 0.000_05, (9.0, 1.0)) {
        state.apply(&event, &market);
        let second = (event.exchange_time_us() - T0) / SECOND;
        if second >= from_second && decided != Some(second) {
            decided = Some(second);
            let received = event.received_time_us();
            let input = DecisionInput::freeze_rolling(&market, &evidence, &state, received, &keys);
            records.extend(measure(&input, &keys));
        }
    }
    records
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
