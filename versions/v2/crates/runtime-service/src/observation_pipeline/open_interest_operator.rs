use std::fmt::Write;

use v2_market_observation::{LimitationSet, MetricSnapshot, OpenInterestObservationSnapshot};

const OPERATOR_OPEN_INTEREST_SCHEMA_VERSION: u32 = 2;

pub(super) fn append_section(
    output: &mut String,
    snapshot: &OpenInterestObservationSnapshot,
    published_at_us: u64,
    settings_revision: u64,
    settings_fingerprint: u64,
    history_dataset: Option<&super::status::HistoricalDatasetMetadata>,
) -> Option<()> {
    let current = snapshot.current;
    write!(
        output,
        ";oi1,{},{},{},{},{},{},{},{},{},{},{},{},{}",
        if history_dataset.is_some() {
            3
        } else {
            OPERATOR_OPEN_INTEREST_SCHEMA_VERSION
        },
        settings_revision,
        settings_fingerprint,
        u8::from(current.is_some()),
        current.map_or(0, |value| value.open_interest_base.to_bits()),
        current.map_or(0, |value| value.identity.source.source_generation),
        current.map_or(0, |value| value.identity.provider_sequence),
        current.map_or(0, |value| value.identity.receive_time_us),
        current.map_or(0, |value| {
            published_at_us.saturating_sub(value.identity.receive_time_us)
        }),
        current.map_or(0, |value| value.requested_cadence_us),
        current
            .and_then(|value| value.observed_cadence_us)
            .unwrap_or_default(),
        u8::from(current.is_some_and(|value| value.rate_limited)),
        limitations(current.map_or_else(LimitationSet::default, |value| value.limitations)),
    )
    .ok()?;
    let quality = snapshot.current_quality;
    write!(
        output,
        ",q,{},{},{},{},{},{},{},{},{},{},{},{}",
        quality.samples,
        quality.drops,
        quality.rate_limits,
        quality.failures,
        quality.last_sample_us,
        quality.observed_cadence_us.unwrap_or_default(),
        quality.backoff_us,
        quality.queue_capacity,
        quality.queue_depth,
        quality.queue_high_water,
        quality.availability.code(),
        limitations(quality.limitations),
    )
    .ok()?;
    append_metric(output, snapshot.relative_change, published_at_us)?;
    append_metric(output, snapshot.marked_quote_amount, published_at_us)?;
    let history = snapshot.history;
    write!(
        output,
        ",h,{},{},{},{},{},{},{},{},{}",
        u8::from(history.enabled),
        history.source_generation,
        history.received_rows,
        history.persisted_rows,
        history.lost_rows,
        history.late_rows,
        history.last_receive_time_us,
        history.availability.code(),
        limitations(history.limitations),
    )
    .ok()?;
    write!(
        output,
        ",s,{},{},{},{},{},{},{}",
        history.requests,
        history.rate_limits,
        history.source_dropped_rows,
        history.source_queue_depth,
        history.source_queue_high_water,
        history.backoff_us,
        limitations(history.source_limitations),
    )
    .ok()?;
    let extension_enabled = history.enabled && history.last_receive_time_us != 0;
    write!(
        output,
        ",x,{},{},{},{},{},{}",
        if extension_enabled {
            published_at_us.saturating_sub(history.last_receive_time_us)
        } else {
            0
        },
        if extension_enabled {
            history.observed_cadence_us.unwrap_or_default()
        } else {
            0
        },
        if extension_enabled {
            history.duplicate_rows
        } else {
            0
        },
        if extension_enabled {
            history.changed_tuple_rows
        } else {
            0
        },
        if extension_enabled {
            history.temporal_regression_rows
        } else {
            0
        },
        if extension_enabled {
            history.settings_mismatch_rows
        } else {
            0
        },
    )
    .ok()?;
    if let Some(dataset) = history_dataset {
        if dataset.settings.revision() != settings_revision
            || dataset.settings.fingerprint() != settings_fingerprint
        {
            return None;
        }
        write!(
            output,
            ",d,{},{},6,{},{},{},{}",
            dataset.state.code(),
            dataset
                .capture
                .as_ref()
                .map_or("", |capture| capture.as_str()),
            dataset.persisted,
            dataset.dropped,
            dataset.lifecycle_code(),
            u8::from(dataset.available)
        )
        .ok()?;
    }
    Some(())
}

fn append_metric(output: &mut String, metric: MetricSnapshot, published_at_us: u64) -> Option<()> {
    write!(
        output,
        ",m,{},{},{},{},{},{},{},{},{}",
        metric.identity.metric.code(),
        metric.identity.formula.code(),
        metric.identity.unit.code(),
        metric.identity.window_us,
        u8::from(metric.value.is_some()),
        metric.value.unwrap_or_default().to_bits(),
        metric.observed_at_us,
        published_at_us.saturating_sub(metric.observed_at_us),
        metric.availability.code(),
    )
    .ok()?;
    write!(output, ",{}", limitations(metric.limitations)).ok()?;
    Some(())
}

fn limitations(value: LimitationSet) -> String {
    let mut output = String::new();
    for limitation in value.iter() {
        if !output.is_empty() {
            output.push('.');
        }
        let _ = write!(output, "{}", limitation.code());
    }
    if output.is_empty() {
        "-".to_owned()
    } else {
        output
    }
}
