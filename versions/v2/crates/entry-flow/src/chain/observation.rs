//! Supervision of virtual paths and the simulated position on each admitted observation.
use super::EntryFlow;
use crate::{Book, FlowRecord, Resumption};
use v2_execution_economics::{BookLevel, sweep_impact};
use v2_execution_port::ExecutionPort;
use v2_risk_contracts::{DepthImpact, TradeSide};
use v2_risk_simulation::Tick;
use v2_runtime_core::{PriceQuotePerBase, UnixMicros};

/// The levels a position of `side` is closed against.
fn exit_side<'a>(book: &Book<'a>, side: TradeSide) -> &'a [BookLevel] {
    match side {
        TradeSide::Long => book.bids,
        TradeSide::Short => book.asks,
    }
}

impl<P: ExecutionPort> EntryFlow<P> {
    /// One aggressor trade at `price`: the resting entries see it.
    pub fn traded(&mut self, now_us: UnixMicros, price: PriceQuotePerBase) {
        self.passive.traded(now_us, price);
        self.rest_traded(now_us, price);
    }

    /// Fence unresolved virtual outcomes across a change of book generation.
    /// A durable open position receives an unobservable tick until the new book is accepted.
    pub fn interrupt_generation(&mut self, now: UnixMicros) -> Vec<FlowRecord> {
        let mut records: Vec<_> = self
            .history
            .interrupt(now)
            .into_iter()
            .map(FlowRecord::Resolved)
            .collect();
        records.extend(
            self.passive
                .interrupt(now)
                .into_iter()
                .map(FlowRecord::Passive),
        );
        records.extend(self.rest_cancel(now));
        records.extend(self.observe(now, None));
        records
    }

    /// One market observation at `now_us`; `book` is `None` while the
    /// book is not valid. Feeds the volatility window, ends the virtual
    /// paths that reached a barrier and lets the open position see it.
    pub fn observe(&mut self, now_us: UnixMicros, book: Option<&Book<'_>>) -> Vec<FlowRecord> {
        let mut records = Vec::new();
        if let Some(last_seen_us) = self.resumed_seen_us.take() {
            records.push(FlowRecord::Resumed(Resumption {
                at_us: now_us,
                last_seen_us,
                blind_us: now_us.saturating_sub(last_seen_us),
            }));
        }
        if let Some(book) = book {
            self.mids.push(now_us, book.mid);
        }
        let mark = book.map(|b| b.mid);
        records.extend(
            self.history
                .advance(now_us, mark)
                .into_iter()
                .map(FlowRecord::Resolved),
        );
        records.extend(
            self.passive
                .advance(now_us, mark)
                .into_iter()
                .map(FlowRecord::Passive),
        );
        records.extend(
            self.followups
                .advance(now_us, mark)
                .into_iter()
                .map(|done| FlowRecord::Followed(Box::new(done))),
        );
        records.extend(self.rest_observe(now_us, book));
        let Some(position) = self.port.open_position() else {
            return records;
        };
        let exit = book.map(|book| exit_side(book, position.side));
        let tick = Tick {
            now_us,
            mark: book.map(|book| book.mid),
            observable: book.is_some(),
            passive_touch: exit.and_then(|levels| levels.first().map(|level| level.price)),
            spread_bps: book.map(|book| book.spread_bps),
            exit_impact: exit.map_or(DepthImpact::Unavailable, |levels| {
                sweep_impact(levels, position.quantity)
            }),
        };
        if let Ok(Some(report)) = self.port.observe(&tick) {
            records.push(FlowRecord::Trade(Box::new(report)));
        }
        records
    }
}
