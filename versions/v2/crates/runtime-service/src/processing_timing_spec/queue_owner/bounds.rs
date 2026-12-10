//! Same-event bounds in the quantized mapper clock; no physical-duration claim.
use super::*;
pub(crate) fn derive(input: Times) -> Result<Bounds, Fault> {
    let (Some(send), Some(pop), Some(age)) = (input.send, input.pop, input.age) else {
        return Err(Fault::Incomplete);
    };
    let points = [send.before, send.after, pop.before, pop.after, age.observed];
    if input.constructed.domain != ClockDomain::MapperMonotonic
        || points
            .iter()
            .any(|p| p.stamp.domain != ClockDomain::MapperMonotonic)
    {
        return Err(Fault::ClockDomain);
    }
    let c = input.constructed.at_us;
    let (s0, s1) = (send.before.stamp.at_us, send.after.stamp.at_us);
    let (p0, p1) = (pop.before.stamp.at_us, pop.after.stamp.at_us);
    let q = age.observed.stamp.at_us;
    if c > s0 || s0 > s1 || p0 > p1 || p1 > q || s0 > p1 || q < c {
        return Err(Fault::ClockOrder);
    }
    if age.literal_us != q.checked_sub(c).ok_or(Fault::ClockOrder)? {
        return Err(Fault::LiteralAge);
    }
    Ok(Bounds {
        producer_held: Range {
            lower_us: s0.checked_sub(c).ok_or(Fault::ClockOrder)?,
            upper_us: s1.min(p1).checked_sub(c).ok_or(Fault::ClockOrder)?,
        },
        receiver_wait: Range {
            // Valid overlapping brackets have a literal zero lower bound.
            lower_us: p0.saturating_sub(s1),
            upper_us: p1.checked_sub(s0).ok_or(Fault::ClockOrder)?,
        },
        post_pop: Range {
            lower_us: q.checked_sub(p1).ok_or(Fault::ClockOrder)?,
            upper_us: q.checked_sub(p0).ok_or(Fault::ClockOrder)?,
        },
        send_cpu_us: paired_cpu(send.before, send.after)?,
        pop_cpu_us: paired_cpu(pop.before, pop.after)?,
        post_pop_cpu_us: paired_cpu(pop.after, age.observed)?,
        missing_cpu: points.iter().any(|p| p.cpu_us.is_none()),
        missing_thread: points.iter().any(|p| p.thread.is_none()),
        quantized_clock_only: true,
    })
}
fn paired_cpu(begin: Point, end: Point) -> Result<Option<u64>, Fault> {
    match (begin.thread, end.thread) {
        (Some(a), Some(b)) if a != b => Err(Fault::Thread),
        (Some(_), Some(_)) => match (begin.cpu_us, end.cpu_us) {
            (Some(a), Some(b)) => Ok(Some(b.checked_sub(a).ok_or(Fault::CpuOrder)?)),
            _ => Ok(None),
        },
        _ => Ok(None),
    }
}
