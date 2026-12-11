//! What the host remembers of single events: aggressor event times for
//! the fitted excitation, the newest liquidation order and the two newest
//! open-interest observations. All of it is bounded by `event_capacity`.
use v2_entry_signals::Direction;
use v2_entry_signals::pieces::{AggressorWindows, EventWindow, LiquidationOrder, OiMove, Rolling};
use v2_entry_signals::units::{BaseQuantity, PriceQuotePerBase, UnixMicros};

/// Open interest with the midpoint it was observed at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OiPoint {
    pub(crate) at_us: UnixMicros,
    pub(crate) open_interest_base: BaseQuantity,
    pub(crate) mid: PriceQuotePerBase,
}

#[derive(Clone, Debug)]
pub(crate) struct EventMemory {
    started_us: Option<UnixMicros>,
    buys: Option<Rolling<UnixMicros>>,
    sells: Option<Rolling<UnixMicros>>,
    pub(crate) liquidation: Option<(LiquidationOrder, UnixMicros)>,
    pub(crate) oi: [Option<OiPoint>; 2],
}

impl EventMemory {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            started_us: None,
            buys: Rolling::new(capacity),
            sells: Rolling::new(capacity),
            liquidation: None,
            oi: [None, None],
        }
    }

    pub(crate) fn trade(&mut self, now_us: UnixMicros, side: Direction) {
        self.started_us.get_or_insert(now_us);
        let ring = match side {
            Direction::Up => &mut self.buys,
            Direction::Down => &mut self.sells,
        };
        if let Some(ring) = ring {
            ring.push(now_us);
        }
    }

    pub(crate) fn liquidated(&mut self, now_us: UnixMicros, order: LiquidationOrder) {
        self.liquidation = Some((order, now_us));
    }

    pub(crate) fn open_interest(&mut self, point: OiPoint) {
        self.oi = [self.oi[1], Some(point)];
    }

    /// The two newest open-interest observations as one move.
    pub(crate) fn oi_move(&self) -> Option<(OiMove, UnixMicros)> {
        let (before, after) = (self.oi[0]?, self.oi[1]?);
        let observed = OiMove {
            oi_before: before.open_interest_base,
            oi_after: after.open_interest_base,
            price_before: before.mid,
            price_after: after.mid,
        };
        Some((observed, after.at_us))
    }

    /// Buy and sell aggressor times of the `window_us` ending at
    /// `now_us`. The window starts no earlier than the first trade seen,
    /// so a young state is not read as a quiet market; `None` before any
    /// trade.
    pub(crate) fn aggressors(
        &self,
        now_us: UnixMicros,
        window_us: u64,
    ) -> Option<AggressorWindows> {
        let start_us = now_us.saturating_sub(window_us).max(self.started_us?);
        let side = |ring: &Option<Rolling<UnixMicros>>| EventWindow {
            start_us,
            end_us: now_us,
            times_us: ring
                .as_ref()
                .map(Rolling::snapshot)
                .unwrap_or_default()
                .into_iter()
                .filter(|at| (start_us..=now_us).contains(at))
                .collect(),
        };
        (start_us < now_us).then(|| AggressorWindows {
            buy: side(&self.buys),
            sell: side(&self.sells),
        })
    }
}
