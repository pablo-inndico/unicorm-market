//! Windowed readings as differences of two grid samples. Every amount
//! keeps the unit it has in the grid; nothing is rescaled here except the
//! two basis-point figures, which go through `edge::bps_of`.
use v2_entry_signals::pieces::{
    AbsorptionWindow, DepthChange, FlowSample, ForcedOverRange, MinuteDelta, OiMove, ShockReading,
    SpotPerpMove,
};

use crate::edge;
use crate::grid::Sample;

/// Displayed depth of both sides at two samples.
pub(crate) fn depth_change(before: &Sample, after: &Sample) -> Option<DepthChange> {
    let (old, new) = (before.book?, after.book?);
    Some(DepthChange {
        bid_before_base: old.bid_depth_base,
        bid_after_base: new.bid_depth_base,
        ask_before_base: old.ask_depth_base,
        ask_after_base: new.ask_depth_base,
    })
}

/// Aggressor base volume between two samples, the midpoint at each and
/// the displayed depth at both.
pub(crate) fn absorption(before: &Sample, after: &Sample) -> Option<AbsorptionWindow> {
    Some(AbsorptionWindow {
        buy_base: after.flow.buy_base - before.flow.buy_base,
        sell_base: after.flow.sell_base - before.flow.sell_base,
        mid_before: before.book?.mid,
        mid_after: after.book?.mid,
        depth: depth_change(before, after)?,
    })
}

/// Aggressor base volume between two samples and the depth at the later.
pub(crate) fn flow_sample(before: &Sample, after: &Sample) -> Option<FlowSample> {
    let book = after.book?;
    Some(FlowSample {
        buy_base: after.flow.buy_base - before.flow.buy_base,
        sell_base: after.flow.sell_base - before.flow.sell_base,
        bid_depth_base: book.bid_depth_base,
        ask_depth_base: book.ask_depth_base,
    })
}

/// `flow_sample` for a slow rung: aggressor flow alone. The depth of
/// both sides is stated equal, so the book leans the reading no way.
pub(crate) fn flow_alone(before: &Sample, after: &Sample) -> Option<FlowSample> {
    let sample = flow_sample(before, after)?;
    let even = (sample.bid_depth_base + sample.ask_depth_base) / 2.0;
    Some(FlowSample {
        bid_depth_base: even,
        ask_depth_base: even,
        ..sample
    })
}

/// Aggressor quote volume between two samples.
pub(crate) fn delta(before: &Sample, after: &Sample) -> MinuteDelta {
    MinuteDelta {
        buy_quote: after.flow.buy_quote - before.flow.buy_quote,
        sell_quote: after.flow.sell_quote - before.flow.sell_quote,
    }
}

/// `(buy - sell) / (buy + sell)` of the base volume between two samples;
/// zero without volume.
pub(crate) fn flow_imbalance(before: &Sample, after: &Sample) -> f64 {
    let buy = after.flow.buy_base - before.flow.buy_base;
    let sell = after.flow.sell_base - before.flow.sell_base;
    let total = buy + sell;
    if total > 0.0 {
        (buy - sell) / total
    } else {
        0.0
    }
}

/// The shock reading of the window `middle -> last`, with `first ->
/// middle` as the window before it.
///
/// V1 read the spread beyond an allowance of its own pressure filter,
/// which V2 does not have; here the excess is the WIDENING of the spread
/// over the window, a hypothesis of this host. The direction signal is
/// the aggressor imbalance of the window and the flip is a change of its
/// sign against the window before.
pub(crate) fn shock(first: &Sample, middle: &Sample, last: &Sample) -> Option<ShockReading> {
    let (old, new) = (middle.book?, last.book?);
    let (earlier, direction) = (flow_imbalance(first, middle), flow_imbalance(middle, last));
    Some(ShockReading {
        price_change_bps: edge::bps_of(new.mid - old.mid, old.mid),
        spread_excess_bps: (new.spread_bps - old.spread_bps).max(0.0),
        pressure_flip: earlier * direction < 0.0,
        depth_before_base: old.bid_depth_base + old.ask_depth_base,
        depth_after_base: new.bid_depth_base + new.ask_depth_base,
        direction_signal: direction,
    })
}

/// Open interest and the midpoint at two samples.
pub(crate) fn oi_move(before: &Sample, after: &Sample) -> Option<OiMove> {
    Some(OiMove {
        oi_before: before.open_interest_base?,
        oi_after: after.open_interest_base?,
        price_before: before.book?.mid,
        price_after: after.book?.mid,
    })
}

/// Liquidated notional by order side between two samples and the
/// aggressor volume of the same stretch.
pub(crate) fn forced(before: &Sample, after: &Sample) -> ForcedOverRange {
    let traded = delta(before, after);
    ForcedOverRange {
        buy_quote: after.beside.forced_buy_quote - before.beside.forced_buy_quote,
        sell_quote: after.beside.forced_sell_quote - before.beside.forced_sell_quote,
        traded_quote: traded.buy_quote + traded.sell_quote,
    }
}

/// The midpoint of spot and of the perpetual at two samples; `None`
/// while either market has no quote at either end.
pub(crate) fn spot_move(before: &Sample, after: &Sample) -> Option<SpotPerpMove> {
    Some(SpotPerpMove {
        spot_before: before.beside.spot_mid?,
        spot_after: after.beside.spot_mid?,
        perp_before: before.book?.mid,
        perp_after: after.book?.mid,
    })
}
