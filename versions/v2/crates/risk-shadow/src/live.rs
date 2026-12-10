//! Live loop: public depth stream -> canonical book -> shadow trade pipeline.
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use v2_execution_economics::{BookDepthImpact, BookLevel, sweep_impact};
use v2_market_data_binance::{AdapterConfig, BinancePublicAdapter};
use v2_risk_contracts::{DepthImpact, LegLiquidity, TradeSide};
use v2_risk_shadow::{
    EntryProbe, InjectedFault, Store, VolatilityBarriers, book_quote, copy_levels,
};
use v2_risk_simulation::{
    EntryView, OpenTrade, Opening, Session, Tick, TradeReport, reference_terms,
};
use v2_runtime_core::{BookDepth, LocalOrderBook, MarketEvent, UnixMicros};

const SYMBOL: &str = "BTCUSDT";
const TICK_US: u64 = 100_000;
const STALE_US: u64 = 3_000_000;
const STATUS_US: u64 = 60_000_000;
const MAX_EVENTS_PER_TURN: usize = 2_048;
const HEARTBEAT_US: u64 = 5_000_000;
const WEEK_AND_A_DAY_US: u64 = 8 * 86_400_000_000;

/// Operator options of one shadow run.
pub struct Options {
    pub duration_us: u64,
    pub cooldown_us: u64,
    /// Simulate entries blocked only by limit breakers (flagged counterfactual).
    pub measurement: bool,
    /// Inject venue and connection faults on a fixed cycle of trades.
    pub inject_faults: bool,
    /// Scale target and stop to realized volatility instead of 30/16 bps.
    pub volatility_barriers: bool,
}

fn now_us() -> UnixMicros {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.unwrap_or_default().as_micros() as u64
}

fn describe(r: &TradeReport) -> String {
    format!(
        "{:?} {:.3} entry {:.1} {:?} exit {:.1} {:?} {:?} hold {:.0}s net {:+.4} ({:+.2} bps) fees {:.4}+{:.4} spread {:.4} impact {:.4} {:?}",
        r.side,
        r.quantity,
        r.entry_price,
        r.entry_liquidity,
        r.exit_price,
        r.exit_liquidity,
        r.exit,
        r.holding_us as f64 / 1e6,
        r.net_quote,
        r.net_bps,
        r.entry_fee_quote,
        r.exit_fee_quote,
        r.half_spread_quote,
        r.impact_quote,
        r.cost_reconciliation
    )
}

/// Rebuilds the limit ledger from persisted fills so a restart cannot
/// forget losses or stops of the current day and week.
fn restored_session(store: &Store, now: UnixMicros, options: &Options) -> Result<Session, String> {
    let mut terms = reference_terms();
    // A taker entry is the only fill the public book can prove.
    terms.legs.entry = LegLiquidity::Taker;
    let since = now.saturating_sub(WEEK_AND_A_DAY_US);
    let mut session = Session::new(terms, since);
    let closed = store
        .closed_trades_since(since)
        .map_err(|e| e.to_string())?;
    for trade in &closed {
        let breakers = session.breakers;
        session.ledger.record_close(
            trade.closed_at_us,
            trade.net_quote,
            trade.by_stop,
            &breakers,
        );
    }
    session.now_us = now;
    session.measure_breakers = options.measurement;
    println!(
        "limit ledger restored from {} persisted trade(s)",
        closed.len()
    );
    Ok(session)
}

/// Runs until the duration elapses and the last position is closed.
pub fn run(store: &mut Store, options: &Options) -> Result<(), String> {
    let started = now_us();
    let note = "public depth only; alternating test probe, not a signal; illustrative fees 2/5 bps";
    store
        .start_run(started, SYMBOL, note)
        .map_err(|e| e.to_string())?;
    let mut session = restored_session(store, started, options)?;
    let mut adapter = BinancePublicAdapter::start(AdapterConfig::btcusdt())?;
    let mut book = LocalOrderBook::new(SYMBOL, BookDepth::L50);
    let mut probe = EntryProbe::new(options.cooldown_us, started + 5_000_000);
    let (mut bids, mut asks): (Vec<BookLevel>, Vec<BookLevel>) = (Vec::new(), Vec::new());
    let mut volatility = VolatilityBarriers::default();
    let round_trip_bps = session.terms.fees.taker_bps + session.terms.fees.maker_bps;
    let (mut opened_trades, mut next_heartbeat) = (0u64, started);
    // A position left open by a previous process is resumed before anything
    // else; if its plan cannot be reproduced it is reported, never guessed.
    let mut open: Option<(Box<OpenTrade>, InjectedFault)> = None;
    if let Some((state, fault)) = store.load_open().map_err(|e| e.to_string())? {
        let gap_s = started.saturating_sub(state.last_seen_us) as f64 / 1e6;
        match OpenTrade::recover(&mut session, "live-probe", &state) {
            Ok(trade) => {
                let detail = format!(
                    "{:?} {:.3} resumed after {gap_s:.0}s down; prices during the gap were not observed",
                    state.side, state.quantity
                );
                println!("[recovered] {detail}");
                store
                    .record_event(started, "recovered", &detail)
                    .map_err(|e| e.to_string())?;
                open = Some((trade, fault));
            }
            Err(error) => {
                let detail = format!(
                    "{:?} {:.3} not resumed: {error:?}",
                    state.side, state.quantity
                );
                println!("[recovery-failed] {detail}");
                store
                    .record_event(started, "recovery-failed", &detail)
                    .map_err(|e| e.to_string())?;
                store.clear_open().map_err(|e| e.to_string())?;
            }
        }
    }
    let (mut next_tick, mut next_status) = (started, started + STATUS_US);
    let event = |store: &Store, at, kind: &str, detail: &str| {
        println!("[{kind}] {detail}");
        store
            .record_event(at, kind, detail)
            .map_err(|e| e.to_string())
    };
    loop {
        for _ in 0..MAX_EVENTS_PER_TURN {
            match adapter.poll()? {
                Some(MarketEvent::DepthSnapshot(snapshot)) => {
                    let _ = book.apply_snapshot_event(&snapshot);
                }
                Some(MarketEvent::Depth(delta)) => {
                    let _ = book.apply_delta(&delta);
                }
                Some(_) => {}
                None => break,
            }
        }
        let now = now_us();
        if now < next_tick {
            sleep(Duration::from_millis(20));
            continue;
        }
        next_tick = now + TICK_US;
        let snapshot = book.snapshot();
        let quote = book_quote(&snapshot, now).filter(|quote| quote.age_us <= STALE_US);
        copy_levels(&snapshot.bids, &mut bids);
        copy_levels(&snapshot.asks, &mut asks);
        if let Some(quote) = quote {
            volatility.push(now, quote.mid);
        }
        let finishing = now >= started + options.duration_us;
        if let Some((trade, fault)) = open.as_mut() {
            // An injected connection loss hides the market from the local
            // process only; the venue keeps seeing the real price.
            let offset = now.saturating_sub(trade.state().opened_at_us);
            let hidden = fault.hides_market(offset);
            let side = trade.figures().side;
            let quantity = trade.figures().quantity;
            // Closing a long sells into the bids; closing a short buys asks.
            let (touch, exit_side) = match side {
                TradeSide::Long => (quote.map(|q| q.bid), &bids),
                TradeSide::Short => (quote.map(|q| q.ask), &asks),
            };
            let tick = Tick {
                now_us: now,
                mark: quote.map(|q| q.mid),
                observable: quote.is_some() && !hidden,
                passive_touch: touch,
                spread_bps: quote.map(|q| q.spread_bps),
                exit_impact: match quote {
                    Some(_) => sweep_impact(exit_side, quantity),
                    None => DepthImpact::Unavailable,
                },
            };
            if let Some(report) = trade.step(&mut session, &tick) {
                store
                    .record_trade(&report, trade.figures(), fault.name())
                    .map_err(|e| e.to_string())?;
                store.clear_open().map_err(|e| e.to_string())?;
                println!("[close] {}", describe(&report));
                open = None;
                probe.rearm(now);
            } else if now >= next_heartbeat {
                next_heartbeat = now + HEARTBEAT_US;
                store
                    .save_open(&trade.state(), *fault)
                    .map_err(|e| e.to_string())?;
            }
        } else if finishing {
            break;
        } else if let Some((quote, barriers, side)) = quote.and_then(|q| {
            // Without a valid fresh book, or before the volatility window is
            // full, there is no candidate to assess.
            let barriers = match options.volatility_barriers {
                true => Some(volatility.barriers(now, round_trip_bps)?),
                false => None,
            };
            Some((q, barriers, probe.poll(now)?))
        }) {
            session.now_us = now;
            if let Some(barriers) = barriers {
                session.terms.target_distance_bps = barriers.target_bps;
                session.terms.stop_distance_bps = barriers.stop_bps;
            }
            let fault = InjectedFault::for_trade(opened_trades, options.inject_faults);
            let view = EntryView {
                side,
                midpoint: quote.mid,
                spread_bps: Some(quote.spread_bps),
                book_age_us: Some(quote.age_us),
                book_valid: true,
                impact: &BookDepthImpact {
                    bids: &bids,
                    asks: &asks,
                },
            };
            match OpenTrade::open(&mut session, "live-probe", fault.venue(), &view) {
                Ok(Opening::Opened(trade)) => {
                    let f = trade.figures();
                    let state = trade.state();
                    let detail = format!(
                        "{side:?} {:.3} at mid {:.1} spread {:.3} bps target {:.1} (+{:.1} bps) stop {:.1} (-{:.1} bps) sigma {} fault {} counterfactual {}",
                        f.quantity,
                        f.origin_midpoint,
                        f.origin_spread_bps,
                        f.target.exit_price,
                        state.target_distance_bps,
                        f.stop.exit_price,
                        state.stop_distance_bps,
                        barriers.map_or("fixed".to_owned(), |b| format!("{:.1} bps", b.sigma_bps)),
                        fault.name(),
                        state.counterfactual
                    );
                    event(store, now, "open", &detail)?;
                    store.save_open(&state, fault).map_err(|e| e.to_string())?;
                    opened_trades += 1;
                    next_heartbeat = now + HEARTBEAT_US;
                    open = Some((trade, fault));
                }
                Ok(Opening::NotOpened(report)) => {
                    println!("[veto] {side:?} blocked by {:?}", report.blocked_by);
                    store.record_veto(&report).map_err(|e| e.to_string())?;
                    probe.rearm(now);
                }
                Err(error) => {
                    event(store, now, "no-plan", &format!("{side:?} {error:?}"))?;
                    probe.rearm(now);
                }
            }
        }
        if now >= next_status {
            next_status = now + STATUS_US;
            let status = adapter.status();
            println!(
                "[status] book {} mid {:?} events {} reconnects {} position {}",
                snapshot.validity,
                quote.map(|q| q.mid),
                status.received_events,
                status.reconnects,
                if open.is_some() { "open" } else { "flat" }
            );
        }
    }
    adapter.stop();
    Ok(())
}
