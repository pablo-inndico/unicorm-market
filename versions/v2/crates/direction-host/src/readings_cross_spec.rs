//! Liquidations and the spot market read over the rungs of the ladder.
use v2_entry_signals::pieces::{Leader, divergence_change_bps, leader};
use v2_entry_signals::{EvidenceFamily, HorizonRole};
use v2_runtime_core::MarketEvent;

use crate::fixtures::{SECOND, T0, liquidation, settings, spot_book, trend_stream};
use crate::readings::Readings;
use crate::readings_spec::value;

type Events = Vec<(MarketEvent, v2_runtime_core::MarketStateSnapshot)>;

/// Eleven minutes of the trending perpetual, 0.2 bps a second, with spot
/// moving 0.3 bps a second beside it and one forced buy of 10 at 400 s.
fn events() -> Events {
    let mut events = Vec::new();
    for (event, market) in trend_stream(1.0, 11 * 60) {
        let after_us = event.exchange_time_us() - T0;
        if matches!(event, MarketEvent::Depth(_)) {
            let second = after_us / SECOND;
            let spot = 100.0 * (0.000_03 * second as f64).exp();
            events.push((spot_book(after_us, second + 1, spot), market.clone()));
            if second == 400 {
                let forced = liquidation(after_us + 100, 1, true, 100.8, 10.0);
                events.push((forced, market.clone()));
            }
        }
        events.push((event, market));
    }
    events
}

fn state(keys: &v2_operation_settings::OperationSnapshot) -> (crate::RollingState, u64) {
    let mut state = crate::RollingState::new(keys);
    for (event, market) in events() {
        state.apply(&event, &market);
    }
    (state, T0 + 11 * 60 * SECOND - 200_000)
}

#[test]
fn liquidations_and_the_spot_lead_are_read_over_the_window_of_each_rung() {
    let keys = settings("");
    let (state, now) = state(&keys);
    let readings = Readings::freeze(&state, now, &keys);
    let [thesis, context_short, ..] = &readings.rungs;

    // Ten minutes: the forced buy against what traded in them.
    let forced = value(&thesis.forced).unwrap();
    assert!((forced.buy_quote - 1_008.0).abs() < 1e-6, "{forced:?}");
    assert_eq!(forced.sell_quote, 0.0);
    assert!(
        (forced.traded_quote - 600.0 * 1.3 * 100.7).abs() < 800.0,
        "{forced:?}"
    );
    // Spot returned 180 bps and the perpetual 120: spot led and the
    // divergence fell by the difference.
    let spot = value(&thesis.spot).unwrap();
    let change = divergence_change_bps(spot).unwrap();
    assert!((change + 60.0).abs() < 2.0, "{change}");
    assert_eq!(leader(spot), Some(Leader::Spot));
    // Twenty minutes are not covered yet.
    let warming = Readings::warming(now);
    assert_eq!(context_short.forced, warming.rungs[1].forced);
    assert_eq!(context_short.spot, warming.rungs[1].spot);
}

#[test]
fn a_spot_quote_never_moves_the_clock_and_a_missing_one_warms_up() {
    let keys = settings("");
    let (mut state, now) = crate::fixtures::trended(&keys, 1.0, 11 * 60);
    // No spot quote was ever seen: nothing to compare the perpetual with.
    let readings = Readings::freeze(&state, now, &keys);
    assert_eq!(readings.rungs[0].spot, Readings::warming(now).rungs[0].spot);
    // No liquidation is a reading of zero forced flow, not a warm-up.
    assert_eq!(value(&readings.rungs[0].forced).unwrap().buy_quote, 0.0);
    // A spot quote stamped an hour ahead on its own clock is taken as a
    // level and later perpetual events are not refused as late.
    let market = crate::fixtures::book(660 * SECOND, 9_000, &[(100.0, 1.0)], &[(100.1, 1.0)]);
    let ahead = spot_book(3_600 * SECOND, 1, 101.0);
    assert_eq!(state.apply(&ahead, &market), crate::Applied::Taken);
    let next = crate::fixtures::trade(660 * SECOND + 1, 99_999, true, 100.1, 1.0);
    assert_eq!(state.apply(&next, &market), crate::Applied::Taken);
}

#[test]
fn both_readings_vote_on_every_slow_rung_as_families_of_their_own() {
    let (records, _) =
        crate::rolling_spec::replay_events("direction.mode = measure", &events(), 659);
    let record = records.last().unwrap();
    let read = |name: &str| {
        let found = record.evidence().iter().find(|read| read.piece() == name);
        found.unwrap_or_else(|| panic!("{name}"))
    };
    let forced = read("liquidation_pressure@thesis");
    assert_eq!(
        (forced.family(), forced.role()),
        (EvidenceFamily::ForcedFlow, HorizonRole::Thesis)
    );
    let spot = read("spot_lead@thesis");
    assert_eq!(
        (spot.family(), spot.role()),
        (EvidenceFamily::Derivatives, HorizonRole::Thesis)
    );
    // 1.3 per cent of the volume forced on the buy side votes up at
    // about two thirds; a move spot led by 60 bps votes up in full.
    let strength = |read: &v2_entry_signals::Evidence| {
        assert_eq!(read.abstention(), None, "{}", read.piece());
        read.signed_strength_at(read.observed_at_us())
    };
    assert!(
        (strength(forced) - 0.645).abs() < 0.01,
        "{}",
        strength(forced)
    );
    assert_eq!(strength(spot), 1.0);
    for rung in ["context_short", "context_mid", "context_long"] {
        assert_eq!(
            read(&format!("spot_lead@{rung}")).role(),
            HorizonRole::Context
        );
        let forced = read(&format!("liquidation_pressure@{rung}"));
        assert_eq!(forced.role(), HorizonRole::Context);
    }
}
