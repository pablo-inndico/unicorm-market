//! Windowed readings as differences of two grid samples. Every amount
//! keeps the unit it has in the grid; nothing is rescaled here except the
//! two basis-point figures, which go through `edge::bps_of`.
use v2_entry_signals::pieces::{
    AbsorptionWindow, DepthChange, FlowMove, FlowSample, MinuteDelta, OiMove, SensitivityWindow,
    ShockReading,
};

use crate::edge;
use crate::grid::Sample;

/// Aggressor base volume between two samples and the midpoint at each.
pub(crate) fn flow_move(before: &Sample, after: &Sample) -> Option<FlowMove> {
    Some(FlowMove {
        buy_base: after.flow.buy_base - before.flow.buy_base,
        sell_base: after.flow.sell_base - before.flow.sell_base,
        mid_before: before.book?.mid,
        mid_after: after.book?.mid,
    })
}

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

pub(crate) fn absorption(before: &Sample, after: &Sample) -> Option<AbsorptionWindow> {
    let flow = flow_move(before, after)?;
    Some(AbsorptionWindow {
        buy_base: flow.buy_base,
        sell_base: flow.sell_base,
        mid_before: flow.mid_before,
        mid_after: flow.mid_after,
        depth: depth_change(before, after)?,
    })
}

pub(crate) fn sensitivity(before: &Sample, after: &Sample) -> Option<SensitivityWindow> {
    Some(SensitivityWindow {
        flow: flow_move(before, after)?,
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
