use super::*;
use v2_runtime_core::{ExactBookLevel, QuantityLots};

pub(super) struct Delta {
    pub before: v2_runtime_core::QuoteAmount,
    pub after: v2_runtime_core::QuoteAmount,
    pub change: ObservedChanges,
}

pub(super) fn changes(
    old: &MarketStateSnapshot,
    new: &MarketStateSnapshot,
    bid: bool,
    center: i128,
    edges: &[f64],
    elapsed: u64,
) -> Vec<Option<Delta>> {
    let (a, b) = if bid {
        (&old.exact_bids, &new.exact_bids)
    } else {
        (&old.exact_asks, &new.exact_asks)
    };
    let mut totals = vec![[0.; 4]; edges.len()];
    let (mut i, mut j, mut band) = (0, 0, 0);
    while i < a.len() || j < b.len() {
        let (price, old_qty, new_qty) = match (a.get(i), b.get(j)) {
            (Some(a), Some(b)) if a.price == b.price => {
                i += 1;
                j += 1;
                (a.price, a.quantity, b.quantity)
            }
            (Some(a), Some(b)) if (bid && a.price > b.price) || (!bid && a.price < b.price) => {
                i += 1;
                (a.price, a.quantity, QuantityLots(0))
            }
            (Some(_), Some(b)) => {
                j += 1;
                (b.price, QuantityLots(0), b.quantity)
            }
            (Some(a), None) => {
                i += 1;
                (a.price, a.quantity, QuantityLots(0))
            }
            (None, Some(b)) => {
                j += 1;
                (b.price, QuantityLots(0), b.quantity)
            }
            (None, None) => break,
        };
        let distance = signed_distance(price.0, bid, center);
        if distance <= 0. {
            continue;
        }
        while band < edges.len() && distance > edges[band] {
            band += 1;
        }
        if band == edges.len() {
            break;
        }
        let [before, after, plus, minus] = &mut totals[band];
        let quote = |qty| {
            let x = new.grid.level(price, qty);
            x.price * x.quantity
        };
        *before += quote(old_qty);
        *after += quote(new_qty);
        let difference = new_qty.0 - old_qty.0;
        if difference >= 0 {
            *plus += quote(QuantityLots(difference));
        } else {
            *minus += quote(QuantityLots(-difference));
        }
    }
    edges
        .iter()
        .zip(totals)
        .map(|(&upper, [before, after, plus, minus])| {
            if !covered(a, bid, center, upper)
                || !covered(b, bid, center, upper)
                || ![before, after, plus, minus].into_iter().all(f64::is_finite)
            {
                return None;
            }
            Some(Delta {
                before,
                after,
                change: ObservedChanges {
                    addition_quote: plus,
                    reduction_quote: minus,
                    net_quote: plus - minus,
                    elapsed_us: elapsed,
                },
            })
        })
        .collect()
}

fn signed_distance(price: i64, bid: bool, center: i128) -> f64 {
    let d = if bid {
        center - i128::from(price) * 2
    } else {
        i128::from(price) * 2 - center
    };
    v2_runtime_core::ratio_to_bps(d as f64 / center as f64).expect("finite exact-grid distance")
}
fn covered(side: &[ExactBookLevel], bid: bool, center: i128, upper: f64) -> bool {
    side.last()
        .is_some_and(|x| signed_distance(x.price.0, bid, center) >= upper)
}

pub(super) fn supports(m: &MarketStateSnapshot, bid: bool, center: i128, upper: f64) -> bool {
    covered(
        if bid { &m.exact_bids } else { &m.exact_asks },
        bid,
        center,
        upper,
    )
}
