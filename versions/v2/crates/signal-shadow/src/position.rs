//! The single open shadow position: recovery after a restart and one step
//! per tick through the same pipeline as the probe shadow.
use v2_execution_economics::{BookLevel, sweep_impact};
use v2_risk_contracts::{DepthImpact, TradeSide};
use v2_risk_shadow::{BookQuote, InjectedFault, Store};
use v2_risk_simulation::{OpenTrade, Session, Tick, TradeReport};
use v2_runtime_core::UnixMicros;
use v2_signal_shadow::CandidateStore;

const HEARTBEAT_US: u64 = 5_000_000;

/// The two stores of the shadow file.
#[derive(Clone, Copy)]
pub struct Stores<'a> {
    pub trades: &'a Store,
    pub candidates: &'a CandidateStore,
}

/// The open trade, the candidate that owns it and its next heartbeat.
pub struct Position {
    pub trade: Box<OpenTrade>,
    pub candidate_id: Option<i64>,
    next_heartbeat_us: UnixMicros,
    /// Only the real position is persisted for restart recovery; a
    /// measurement lives in memory and is dropped by a restart.
    persisted: bool,
}

fn text<E: ToString>(error: E) -> String {
    error.to_string()
}

pub fn describe(r: &TradeReport) -> String {
    format!(
        "{} {:?} {:.3} entry {:.1} {:?} exit {:.1} {:?} {:?} hold {:.0}s net {:+.4} ({:+.2} bps) fees {:.4}+{:.4} spread {:.4} impact {:.4} {:?} counterfactual {}",
        r.name,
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
        r.cost_reconciliation,
        r.counterfactual
    )
}

impl Position {
    /// Persists a freshly opened trade and its owning candidate.
    pub fn opened(
        stores: Stores<'_>,
        trade: Box<OpenTrade>,
        candidate_id: i64,
        now_us: UnixMicros,
    ) -> Result<Self, String> {
        let persisted = !trade.state().counterfactual;
        if persisted {
            let state = trade.state();
            let saved = stores.trades.save_open(&state, InjectedFault::None);
            saved.map_err(text)?;
            let marked = stores.candidates.set_open_candidate(candidate_id);
            marked.map_err(text)?;
        }
        Ok(Self {
            trade,
            candidate_id: Some(candidate_id),
            next_heartbeat_us: now_us + HEARTBEAT_US,
            persisted,
        })
    }
    /// Resumes a position a previous process left open. If its plan cannot
    /// be reproduced it is reported and dropped, never guessed.
    pub fn recover(
        stores: Stores<'_>,
        session: &mut Session,
        now_us: UnixMicros,
    ) -> Result<Option<Self>, String> {
        let Some((state, _)) = stores.trades.load_open().map_err(text)? else {
            return Ok(None);
        };
        let gap_s = now_us.saturating_sub(state.last_seen_us) as f64 / 1e6;
        match OpenTrade::recover(session, "recovered", &state) {
            Ok(trade) => {
                let detail = format!(
                    "{:?} {:.3} resumed after {gap_s:.0}s down; prices during the gap were not observed",
                    state.side, state.quantity
                );
                println!("[recovered] {detail}");
                stores
                    .trades
                    .record_event(now_us, "recovered", &detail)
                    .map_err(text)?;
                Ok(Some(Self {
                    trade,
                    candidate_id: stores.candidates.open_candidate().map_err(text)?,
                    next_heartbeat_us: now_us,
                    persisted: true,
                }))
            }
            Err(error) => {
                let detail = format!(
                    "{:?} {:.3} not resumed: {error:?}",
                    state.side, state.quantity
                );
                println!("[recovery-failed] {detail}");
                stores
                    .trades
                    .record_event(now_us, "recovery-failed", &detail)
                    .map_err(text)?;
                stores.trades.clear_open().map_err(text)?;
                Ok(None)
            }
        }
    }
    /// Whether this is a vetoed trade simulated as a measurement.
    pub fn is_measurement(&self) -> bool {
        self.trade.state().counterfactual
    }
    /// Stops persisting this position: it then lives in memory only.
    pub fn forget(&mut self, stores: Stores<'_>) -> Result<(), String> {
        self.persisted = false;
        stores.trades.clear_open().map_err(text)
    }
    /// Advances the position by one tick. Returns `true` when it closed;
    /// the trade is then persisted and linked to its candidate.
    pub fn step(
        &mut self,
        stores: Stores<'_>,
        session: &mut Session,
        now_us: UnixMicros,
        quote: Option<BookQuote>,
        bids: &[BookLevel],
        asks: &[BookLevel],
    ) -> Result<bool, String> {
        let figures = *self.trade.figures();
        // Closing a long sells into the bids; closing a short buys asks.
        let (touch, exit_side) = match figures.side {
            TradeSide::Long => (quote.map(|q| q.bid), bids),
            TradeSide::Short => (quote.map(|q| q.ask), asks),
        };
        let tick = Tick {
            now_us,
            mark: quote.map(|q| q.mid),
            observable: quote.is_some(),
            passive_touch: touch,
            spread_bps: quote.map(|q| q.spread_bps),
            exit_impact: match quote {
                Some(_) => sweep_impact(exit_side, figures.quantity),
                None => DepthImpact::Unavailable,
            },
        };
        let Some(report) = self.trade.step(session, &tick) else {
            if self.persisted && now_us >= self.next_heartbeat_us {
                self.next_heartbeat_us = now_us + HEARTBEAT_US;
                stores
                    .trades
                    .save_open(&self.trade.state(), InjectedFault::None)
                    .map_err(text)?;
            }
            return Ok(false);
        };
        stores
            .trades
            .record_trade(&report, &figures, "None")
            .map_err(text)?;
        if self.persisted {
            stores.trades.clear_open().map_err(text)?;
        }
        if let Some(candidate_id) = self.candidate_id {
            if let Some(trade_id) = stores.candidates.latest_trade_id().map_err(text)? {
                stores
                    .candidates
                    .link_trade(candidate_id, trade_id)
                    .map_err(text)?;
            }
        }
        println!("[close] {}", describe(&report));
        Ok(true)
    }
}
