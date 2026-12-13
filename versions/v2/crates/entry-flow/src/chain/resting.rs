//! The maker entry of a rebound: a limit at the touch that waits to be
//! traded through, then goes to Entry Risk at its own price.
//!
//! Fill rule: the one of `passive`, a trade through the limit by at least
//! `passive.tick_quote` within `channel.rest_us`; a print at the limit is
//! not a fill because the queue ahead is unknown. Entry Risk judges the
//! plan when it fills, with a maker entry leg and the limit as the
//! origin price, so it sees the market as it is then and keeps its veto.
//! Until then the chain is busy and the port stays free. A resting order
//! is never persisted: a stop or a new book generation cancels it as not
//! filled.
use v2_entry_signals::Direction;
use v2_execution_economics::BookDepthImpact;
use v2_execution_port::{Answer, ExecutionPort, Offer};
use v2_risk_contracts::LegLiquidity;
use v2_risk_simulation::EntryView;
use v2_runtime_core::{PriceQuotePerBase, UnixMicros};

use super::{EntryFlow, NAME};
use crate::record::{Book, Candidate, FlowRecord, Verdict};
use crate::terms::Placement;
use crate::{Barriers, EmpiricalUtility, Source, plan_terms};

/// A limit resting at the touch for one rebound.
#[derive(Clone, Debug)]
pub(super) struct Resting {
    candidate: Candidate,
    direction: Direction,
    limit: PriceQuotePerBase,
    barriers: Barriers,
    until_us: UnixMicros,
    filled_at_us: Option<UnixMicros>,
}

impl<P: ExecutionPort> EntryFlow<P> {
    /// Rests the maker entry of `candidate`.
    pub(super) fn rest(
        &mut self,
        candidate: Candidate,
        direction: Direction,
        limit: PriceQuotePerBase,
        barriers: Barriers,
    ) {
        let until_us = candidate
            .at_us
            .saturating_add(self.settings.direction.channel.rest_us);
        self.resting = Some(Resting {
            candidate,
            direction,
            limit,
            barriers,
            until_us,
            filled_at_us: None,
        });
    }

    /// One aggressor trade: fills the resting limit when it traded through.
    pub(super) fn rest_traded(&mut self, now_us: UnixMicros, price: PriceQuotePerBase) {
        let tick = self.settings.direction.passive.tick_quote * (1.0 - 1e-9);
        let Some(rest) = self.resting.as_mut() else {
            return;
        };
        let through = match rest.direction {
            Direction::Up => rest.limit - price >= tick,
            Direction::Down => price - rest.limit >= tick,
        };
        let in_time = now_us >= rest.candidate.at_us && now_us <= rest.until_us;
        if rest.filled_at_us.is_none() && price.is_finite() && in_time && through {
            rest.filled_at_us = Some(now_us);
        }
    }

    /// Cancels a resting limit that cannot be followed any more.
    pub(super) fn rest_cancel(&mut self, now_us: UnixMicros) -> Option<FlowRecord> {
        let rest = self.resting.take()?;
        Some(ended(rest.candidate, now_us, Verdict::NotFilled))
    }

    /// One observation: a filled limit goes to Entry Risk on the first
    /// valid book; an unfilled one past its time is not filled.
    pub(super) fn rest_observe(
        &mut self,
        now_us: UnixMicros,
        book: Option<&Book<'_>>,
    ) -> Option<FlowRecord> {
        let rest = self.resting.as_ref()?;
        match (rest.filled_at_us, book) {
            (Some(_), Some(book)) => {
                let rest = self.resting.take()?;
                Some(self.open_rested(rest, now_us, book))
            }
            (None, _) if now_us > rest.until_us => self.rest_cancel(now_us),
            _ => None,
        }
    }

    fn open_rested(&mut self, rest: Resting, now_us: UnixMicros, book: &Book<'_>) -> FlowRecord {
        use v2_execution_port::ExecutionError::PlanUnavailable;
        let keys = &self.settings;
        let side = rest.candidate.side;
        let mut terms = plan_terms(
            &keys.execution,
            &Placement {
                side,
                midpoint: rest.limit,
                spread_bps: book.spread_bps,
                target_bps: rest.barriers.target_bps,
                stop_bps: rest.barriers.stop_bps,
            },
        );
        terms.legs.entry = LegLiquidity::Maker;
        let impact = BookDepthImpact {
            bids: book.bids,
            asks: book.asks,
        }
        .cached();
        let view = EntryView {
            side,
            midpoint: rest.limit,
            spread_bps: Some(book.spread_bps),
            book_age_us: Some(book.age_us),
            book_valid: true,
            impact: &impact,
        };
        let estimate = self.history.estimate(Source::Rebound, rest.direction);
        let offer = Offer {
            name: NAME,
            now_us,
            view: &view,
            utility: &EmpiricalUtility(estimate),
            policy: &self.policy,
            terms,
        };
        let mut candidate = Candidate {
            mid: rest.limit,
            spread_bps: book.spread_bps,
            ..rest.candidate
        };
        let prepared = match offer.prepare() {
            Ok(prepared) => prepared,
            Err(error) => {
                return ended(candidate, now_us, Verdict::Refused(PlanUnavailable(error)));
            }
        };
        candidate.figures = Some(*prepared.figures());
        candidate.reward_risk = prepared.reward_risk();
        if self.port.has_open_position() {
            return ended(candidate, now_us, Verdict::Busy);
        }
        let verdict = match self.port.open_prepared(&prepared) {
            Ok(Answer::Opened) => Verdict::Opened,
            Ok(Answer::Vetoed(rules)) => Verdict::Vetoed(rules),
            Err(error) => Verdict::Refused(error),
        };
        ended(candidate, now_us, verdict)
    }
}

/// The record of a resting candidate's end, stamped when it ended.
fn ended(candidate: Candidate, at_us: UnixMicros, verdict: Verdict) -> FlowRecord {
    FlowRecord::Candidate(Box::new(Candidate {
        at_us,
        verdict,
        ..candidate
    }))
}
