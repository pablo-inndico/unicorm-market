use std::{collections::VecDeque, sync::atomic::Ordering};

use crate::observation::{
    HistoricalOpenInterestDisposition, ObservationLossLineage, ObservationRecord, RecorderStatus,
};

pub(super) fn receive_boundary(rows: &[ObservationRecord], minimum: bool) -> u64 {
    let values = rows
        .iter()
        .map(|row| row.observation.header.sample.receive_time_us);
    if minimum { values.min() } else { values.max() }.unwrap_or_default()
}

pub(super) fn snapshot_causal_losses(
    status: &RecorderStatus,
    receive_time_max_us: u64,
    take_all: bool,
) -> Result<(Vec<ObservationLossLineage>, usize), String> {
    let pending = status.losses.lock().map_err(|_| "loss lineage lock")?;
    let selected = pending
        .iter()
        .filter(|loss| take_all || loss.receive_time_us <= receive_time_max_us)
        .cloned()
        .collect();
    Ok((selected, pending.len()))
}

pub(super) fn snapshot_causal_dispositions(
    status: &RecorderStatus,
    receive_time_max_us: u64,
    take_all: bool,
) -> Result<(Vec<HistoricalOpenInterestDisposition>, usize), String> {
    let pending = status
        .historical_dispositions
        .lock()
        .map_err(|_| "historical disposition lock")?;
    let selected = pending
        .iter()
        .filter(|value| take_all || value.receive_time_us <= receive_time_max_us)
        .cloned()
        .collect();
    Ok((selected, pending.len()))
}

pub(super) fn commit_causal_losses(
    status: &RecorderStatus,
    snapshot_len: usize,
    receive_time_max_us: u64,
    take_all: bool,
    expected_count: usize,
) -> Result<(), String> {
    let mut pending = status.losses.lock().map_err(|_| "loss lineage lock")?;
    if pending.len() < snapshot_len {
        return Err("loss lineage snapshot changed before durable commit".to_owned());
    }
    let mut retained = VecDeque::with_capacity(pending.len());
    let mut committed = 0_usize;
    for _ in 0..snapshot_len {
        let loss = pending.pop_front().ok_or("loss lineage prefix missing")?;
        if take_all || loss.receive_time_us <= receive_time_max_us {
            committed += 1;
        } else {
            retained.push_back(loss);
        }
    }
    retained.append(&mut pending);
    *pending = retained;
    if committed != expected_count {
        return Err("loss lineage durable prefix mismatch".to_owned());
    }
    Ok(())
}

pub(super) fn commit_causal_dispositions(
    status: &RecorderStatus,
    snapshot_len: usize,
    receive_time_max_us: u64,
    take_all: bool,
    expected_count: usize,
) -> Result<(), String> {
    let mut pending = status
        .historical_dispositions
        .lock()
        .map_err(|_| "historical disposition lock")?;
    if pending.len() < snapshot_len {
        return Err("historical disposition snapshot changed before durable commit".to_owned());
    }
    let mut retained = VecDeque::with_capacity(pending.len());
    let mut committed = 0_usize;
    for _ in 0..snapshot_len {
        let disposition = pending
            .pop_front()
            .ok_or("historical disposition prefix missing")?;
        if take_all || disposition.receive_time_us <= receive_time_max_us {
            committed += 1;
        } else {
            retained.push_back(disposition);
        }
    }
    retained.append(&mut pending);
    *pending = retained;
    if committed != expected_count {
        return Err("historical disposition durable prefix mismatch".to_owned());
    }
    Ok(())
}

pub(super) fn commit_counter_prefix(counter: &std::sync::atomic::AtomicU64, committed: u64) {
    let _ = counter.fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
        Some(current.saturating_sub(committed))
    });
}

pub(super) fn combined_receive_boundary(
    rows: &[ObservationRecord],
    losses: &[ObservationLossLineage],
    dispositions: &[HistoricalOpenInterestDisposition],
    minimum: bool,
) -> u64 {
    let values = rows
        .iter()
        .map(|row| row.observation.header.sample.receive_time_us)
        .chain(losses.iter().map(|loss| loss.receive_time_us))
        .chain(dispositions.iter().map(|value| value.receive_time_us));
    if minimum { values.min() } else { values.max() }.unwrap_or_default()
}
