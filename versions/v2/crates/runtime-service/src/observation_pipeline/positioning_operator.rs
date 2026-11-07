//! Optional F1 appendix over one runtime-owned immutable snapshot.
use std::fmt::Write;
use v2_market_observation::positioning::snapshot::GlobalAccountObservationSnapshot;

pub(super) fn append_section(
    output: &mut String,
    s: &GlobalAccountObservationSnapshot,
) -> Option<()> {
    let bits = s
        .limitations
        .iter()
        .fold(0u64, |bits, c| bits | (1u64 << (c.code() - 1)));
    write!(
        output,
        ";ga1,1,{},{},{},{},{},{},{},{},{}",
        s.settings_revision,
        s.settings_fingerprint,
        s.assessed_at_us,
        s.source_generation,
        s.request_watermark,
        s.reported_receipts,
        s.distinct_periods,
        s.availability.code(),
        bits
    )
    .ok()?;
    for age in [s.provider_age_us, s.receipt_age_us, s.quality_age_us] {
        optional(output, age)?;
    }
    write!(output, ",{}", s.unknown_lineage_overflows).ok()?;
    if let Some(fact) = s.latest {
        let v = fact.details;
        write!(
            output,
            ",1,{},{},{},{},{},{},{},{},{}",
            v.long_short_ratio.to_bits(),
            v.long_account_fraction.to_bits(),
            v.short_account_fraction.to_bits(),
            v.period_us,
            v.period_end_us,
            fact.header.sample.receive_time_us,
            v.request_started_us,
            v.request_sequence,
            fact.header.sample.source.pair.as_str()
        )
        .ok()?;
    } else {
        output.push_str(",0,0,0,0,0,0,0,0,0,-");
    }
    if let Some(q) = s.quality {
        write!(
            output,
            ",1,{},{},{}",
            q.details.kind.code(),
            q.details.assessment_sequence,
            q.details.assessed_at_us
        )
        .ok()?;
        optional(output, q.details.request_sequence)?;
        if let Some(t) = q.details.telemetry {
            write!(
                output,
                ",1,{},{},{},{},{},{},{},{}",
                t.requests,
                t.rate_limits,
                t.queue_depth,
                t.queue_high_water,
                t.dropped_outputs,
                t.backoff_us,
                t.queue_capacity,
                t.last_request_sequence
            )
            .ok()?;
        } else {
            output.push_str(",0,0,0,0,0,0,0,0,0");
        }
    } else {
        output.push_str(",0,0,0,0,-,0,0,0,0,0,0,0,0,0");
    }
    Some(())
}
fn optional(output: &mut String, value: Option<u64>) -> Option<()> {
    match value {
        Some(v) => write!(output, ",{v}").ok(),
        None => {
            output.push_str(",-");
            Some(())
        }
    }
}
