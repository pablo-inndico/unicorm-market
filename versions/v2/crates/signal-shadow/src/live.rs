//! Live loop: public feeds -> signals -> candidates -> Risk -> shadow trade.
use crate::feeds::Feeds;
use crate::position::{Position, Stores};
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use v2_entry_signals::MinuteBars;
use v2_execution_economics::BookLevel;
use v2_risk_contracts::LegLiquidity;
use v2_risk_shadow::{Store, VolatilityBarriers, book_quote, copy_levels};
use v2_risk_simulation::{Session, reference_terms};
use v2_runtime_core::UnixMicros;
use v2_signal_shadow::{
    Algorithm, Calibration, CandidateRow, CandidateStore, MarketView, PathBook, SignalBoard, Slots,
    decide,
};

const SYMBOL: &str = "BTCUSDT";
const TICK_US: u64 = 100_000;
const STALE_US: u64 = 3_000_000;
const STATUS_US: u64 = 60_000_000;
const WEEK_AND_A_DAY_US: u64 = 8 * 86_400_000_000;
const NOTE: &str = "public depth and trades; V2-6 signals (ofi, queue-depletion, sweep) with \
    provisional empirical first-passage probabilities; net-utility rule enforced; \
    illustrative fees 2/5 bps";

/// Operator options of one run.
pub struct Options {
    pub duration_us: u64,
    /// Simulate entries blocked only by the net-utility rule or a limit
    /// breaker, flagged counterfactual with the vetoing rule on record;
    /// they never move the real limits. Safety and data vetoes stay vetoes.
    pub measure_vetoed: bool,
}

fn now_us() -> UnixMicros {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.unwrap_or_default().as_micros() as u64
}

fn text<E: ToString>(error: E) -> String {
    error.to_string()
}

/// Rebuilds the limit ledger from persisted fills so a restart cannot
/// forget losses or stops of the current day and week.
fn restored_session(store: &Store, now: UnixMicros, options: &Options) -> Result<Session, String> {
    let mut terms = reference_terms();
    // A taker entry is the only fill the public book can prove.
    terms.legs.entry = LegLiquidity::Taker;
    let since = now.saturating_sub(WEEK_AND_A_DAY_US);
    let mut session = Session::new(terms, since);
    let closed = store.closed_trades_since(since).map_err(text)?;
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
    session.measure_utility = options.measure_vetoed;
    session.measure_breakers = options.measure_vetoed;
    println!(
        "limit ledger restored from {} persisted trade(s)",
        closed.len()
    );
    Ok(session)
}

/// Rebuilds the first-passage samples from resolved candidates. Paths the
/// previous process left open are censored first: nobody watched them.
fn restored_calibration(
    candidates: &CandidateStore,
    now: UnixMicros,
) -> Result<Calibration, String> {
    let censored = candidates.censor_unresolved(now).map_err(text)?;
    let mut calibration = Calibration::default();
    let outcomes = candidates.resolved_outcomes().map_err(text)?;
    for (algorithm, side, bucket, outcome) in &outcomes {
        calibration.record(*algorithm, *side, *bucket, *outcome);
    }
    println!(
        "calibration restored from {} resolved candidate(s); {censored} unwatched path(s) censored",
        outcomes.len()
    );
    Ok(calibration)
}

fn describe(id: i64, row: &CandidateRow) -> String {
    let number = |value: Option<f64>| value.map_or("-".to_owned(), |v| format!("{v:.3}"));
    format!(
        "#{id} {} {:?} {} ctx {} [{}] mid {:.1} tp {:.1} sl {:.1} qty {} n {} pT {} pS {} pO {} eu {} +/- {} bps {}",
        row.algorithm.name(),
        row.side,
        row.decision,
        row.context_bucket,
        row.signal_detail,
        row.mid,
        row.target_bps,
        row.stop_bps,
        number(row.quantity),
        row.samples.unwrap_or(0),
        number(row.p_target),
        number(row.p_stop),
        number(row.p_timeout),
        number(row.expected_bps),
        number(row.uncertainty_bps),
        row.blocked_by.as_deref().unwrap_or("")
    )
}

/// Runs until the duration elapses and the last position is closed.
pub fn run(
    store: &mut Store,
    candidates: &mut CandidateStore,
    options: &Options,
) -> Result<(), String> {
    let started = now_us();
    store.start_run(started, SYMBOL, NOTE).map_err(text)?;
    candidates.adopt_latest_run().map_err(text)?;
    let mut session = restored_session(store, started, options)?;
    let mut calibration = restored_calibration(candidates, started)?;
    let mut feeds = Feeds::start()?;
    let mut board = SignalBoard::new(started);
    let mut paths = PathBook::default();
    let mut volatility = VolatilityBarriers::default();
    // One day of minute bars, restored so range and trend survive a restart.
    let mut bars = MinuteBars::default();
    let day_ago = (started / 60_000_000).saturating_sub(1_440);
    for bar in candidates.load_bars(day_ago).map_err(text)? {
        bars.restore(bar);
    }
    println!(
        "context restored from {} minute bar(s)",
        bars.completed().count()
    );
    let (mut bids, mut asks): (Vec<BookLevel>, Vec<BookLevel>) = (Vec::new(), Vec::new());
    let round_trip_bps = session.terms.fees.taker_bps + session.terms.fees.maker_bps;
    let stores = Stores {
        trades: store,
        candidates,
    };
    // Real trades and flagged measurements use separate slots. Only the
    // real one is persisted; a recovered measurement continues in memory.
    let (mut real, mut measured) = (None, None);
    if let Some(mut position) = Position::recover(stores, &mut session, started)? {
        if position.is_measurement() {
            position.forget(stores)?;
            measured = Some(position);
        } else {
            real = Some(position);
        }
    }
    let (mut next_tick, mut next_status) = (started, started + STATUS_US);
    let (mut proposed, mut resolved_paths, mut opened) = (0u64, 0u64, 0u64);
    loop {
        let now = now_us();
        feeds.drain(now, &mut board, &mut bars);
        if now < next_tick {
            sleep(Duration::from_millis(20));
            continue;
        }
        next_tick = now + TICK_US;
        let snapshot = feeds.book.snapshot();
        let quote = book_quote(&snapshot, now).filter(|quote| quote.age_us <= STALE_US);
        copy_levels(&snapshot.bids, &mut bids);
        copy_levels(&snapshot.asks, &mut asks);
        if let Some(quote) = quote {
            volatility.push(now, quote.mid);
            if let Some(completed) = bars.push_mid(now, quote.mid) {
                candidates.save_bar(&completed).map_err(text)?;
            }
            for r in paths.observe(now, quote.mid) {
                candidates
                    .resolve(r.candidate_id, r.outcome, now, r.return_bps, r.net_quote)
                    .map_err(text)?;
                calibration.record(r.algorithm, r.side, r.bucket, r.outcome);
                resolved_paths += 1;
            }
        }
        // Polled on every tick: it also keeps the signal scales current.
        let proposals = board.poll(now);
        for slot in [&mut real, &mut measured] {
            if let Some(position) = slot.as_mut() {
                if position.step(stores, &mut session, now, quote, &bids, &asks)? {
                    *slot = None;
                }
            }
        }
        let finishing = now >= started + options.duration_us;
        if finishing && real.is_none() && measured.is_none() {
            break;
        }
        // Without a valid fresh book, or before the volatility window is
        // full, there is no candidate to assess.
        let barriers = quote.and_then(|_| volatility.barriers(now, round_trip_bps));
        if let (false, Some(quote), Some(barriers)) = (finishing, quote, barriers) {
            for proposal in &proposals {
                let view = MarketView {
                    now_us: now,
                    quote,
                    bids: &bids,
                    asks: &asks,
                    barriers,
                    context: bars.context(now, quote.mid),
                };
                let slots = Slots {
                    real_open: real.is_some(),
                    measured_open: measured.is_some(),
                };
                let decided = decide(&mut session, &calibration, proposal, &view, slots);
                let id = candidates.insert(&decided.row).map_err(text)?;
                proposed += 1;
                if let Some(path) = decided.path {
                    paths.add(id, path);
                }
                let line = describe(id, &decided.row);
                println!("[candidate] {line}");
                if let Some(trade) = decided.trade {
                    store.record_event(now, "open", &line).map_err(text)?;
                    let position = Position::opened(stores, trade, id, now)?;
                    if position.is_measurement() {
                        measured = Some(position);
                    } else {
                        real = Some(position);
                    }
                    opened += 1;
                }
            }
        }
        if now >= next_status {
            next_status = now + STATUS_US;
            let samples: Vec<String> = Algorithm::ALL
                .iter()
                .map(|a| {
                    let count = |side| calibration.count(*a, side);
                    format!(
                        "{} L{}/S{}",
                        a.name(),
                        count(v2_risk_contracts::TradeSide::Long),
                        count(v2_risk_contracts::TradeSide::Short)
                    )
                })
                .collect();
            println!(
                "[status] book {} mid {:?} barriers {} candidates {proposed} resolved {resolved_paths} open-paths {} trades {opened} position {} trade-events {} | {} | samples {}",
                snapshot.validity,
                quote.map(|q| q.mid),
                if barriers.is_some() {
                    "ready"
                } else {
                    "warming"
                },
                paths.len(),
                match (real.is_some(), measured.is_some()) {
                    (true, true) => "real+measured",
                    (true, false) => "real",
                    (false, true) => "measured",
                    (false, false) => "flat",
                },
                feeds.trade_events,
                feeds.status(),
                samples.join(" ")
            );
        }
    }
    feeds.stop();
    Ok(())
}
