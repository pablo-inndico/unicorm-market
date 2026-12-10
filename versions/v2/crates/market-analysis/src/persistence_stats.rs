use super::*;

pub(super) fn reading(
    a: Anchor,
    index: usize,
    samples: &VecDeque<Sample>,
    window: u64,
    max_gap: u64,
    min_coverage: u16,
) -> PricePersistence {
    let now = samples.back().unwrap().at;
    let cutoff = now.saturating_sub(window).max(a.born);
    let mask = 1 << index;
    let mut known = 0u64;
    let mut occupied = 0u64;
    let mut longest = 0;
    let mut start = None;
    let mut current = 0;
    for (left, right) in samples.iter().zip(samples.iter().skip(1)) {
        let begin = left.at.max(cutoff);
        if right.at <= begin {
            continue;
        }
        let qualified_interval = left.at >= a.born
            && right.at - left.at <= max_gap
            && left.known & right.known & mask != 0;
        if qualified_interval {
            known += right.at - begin;
        }
        if qualified_interval && left.qualified & right.qualified & mask != 0 {
            occupied += right.at - begin;
            let first = *start.get_or_insert(begin);
            current = right.at - first;
            longest = longest.max(current);
        } else {
            start = None;
            current = 0;
        }
    }
    let coverage = ((u128::from(known) * 10000) / u128::from(window)).min(10000) as u16;
    let ready = now - a.born >= window && coverage >= min_coverage;
    PricePersistence {
        side: a.side,
        price_ticks: a.price,
        price: a.display,
        occupancy_proxy: if known > 0 {
            Reading::Value(occupied as f64 / known as f64)
        } else {
            Reading::Unavailable(BookReason::UnknownInterval)
        },
        temporal_coverage_bps: coverage,
        longest_sampled_run_us: longest,
        current_sampled_run_us: current,
        ready,
    }
}
