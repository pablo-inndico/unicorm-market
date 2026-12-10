use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

use super::{
    RpiDepthRecord, RpiDepthRecorderLossCause, RpiDepthRecorderLossLineage,
    writer::{RpiDepthRecorderConfig, RpiDepthRecorderPressure, RpiDepthRecorderStatus},
};

pub(super) struct RecorderMessage {
    pub(super) row: Vec<u8>,
    pub(super) charge: usize,
    pub(super) admission_time_us: u64,
    pub(super) flush_before: bool,
}

pub(super) enum ReservationFailure {
    Item,
    Byte,
}

/// Owns accepted encoding input until its storage is destroyed, then transfers row custody.
pub(super) struct RowReservation<'a> {
    state: &'a RecorderState,
    pending: Option<RpiDepthRecord>,
    charge: usize,
    input_bytes: usize,
    active: bool,
}
impl RowReservation<'_> {
    pub(super) fn record(&self) -> &RpiDepthRecord {
        self.pending.as_ref().expect("encoding input retained")
    }
    pub(super) fn release_input(&mut self) {
        drop(self.pending.take());
        if self.input_bytes != 0 {
            self.state.release(self.input_bytes, 0);
            self.charge -= self.input_bytes;
            self.input_bytes = 0;
        }
    }
    pub(super) fn commit(mut self) {
        self.release_input();
        self.active = false;
    }
}
impl Drop for RowReservation<'_> {
    fn drop(&mut self) {
        drop(self.pending.take());
        if self.active {
            self.state.release(self.charge, 1);
        }
    }
}

pub(super) struct RecorderState {
    config: RpiDepthRecorderConfig,
    depth: AtomicUsize,
    high_water: AtomicUsize,
    bytes: AtomicUsize,
    byte_high_water: AtomicUsize,
    drops: AtomicU64,
    lineage_overflow: AtomicU64,
    segments: AtomicU64,
    records: AtomicU64,
    complete: AtomicU64,
    failed: AtomicBool,
    losses: Mutex<VecDeque<RpiDepthRecorderLossLineage>>,
    last_error: Mutex<Option<String>>,
}

impl RecorderState {
    pub(super) fn new(config: RpiDepthRecorderConfig) -> Self {
        Self {
            config,
            depth: AtomicUsize::new(0),
            high_water: AtomicUsize::new(0),
            bytes: AtomicUsize::new(0),
            byte_high_water: AtomicUsize::new(0),
            drops: AtomicU64::new(0),
            lineage_overflow: AtomicU64::new(0),
            segments: AtomicU64::new(0),
            records: AtomicU64::new(0),
            complete: AtomicU64::new(0),
            failed: AtomicBool::new(false),
            losses: Mutex::new(VecDeque::with_capacity(config.loss_lineage_capacity)),
            last_error: Mutex::new(None),
        }
    }

    pub(super) fn config(&self) -> RpiDepthRecorderConfig {
        self.config
    }

    pub(super) fn reserve_record(
        &self,
        record: RpiDepthRecord,
        row_charge: usize,
        input_bytes: usize,
    ) -> Result<RowReservation<'_>, ReservationFailure> {
        let charge = row_charge
            .checked_add(input_bytes)
            .ok_or(ReservationFailure::Byte)?;
        self.reserve(charge)?;
        Ok(RowReservation {
            state: self,
            pending: Some(record),
            charge,
            input_bytes,
            active: true,
        })
    }

    pub(super) fn reserve(&self, charge: usize) -> Result<(), ReservationFailure> {
        let depth = self
            .depth
            .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |value| {
                (value < self.config.item_capacity).then_some(value + 1)
            })
            .map_err(|_| ReservationFailure::Item)?;
        if self
            .bytes
            .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |value| {
                value.checked_add(charge).filter(|next| {
                    *next
                        <= self
                            .config
                            .byte_capacity
                            .saturating_sub(self.config.segment_max_bytes)
                })
            })
            .is_err()
        {
            self.depth.fetch_sub(1, Ordering::Relaxed);
            return Err(ReservationFailure::Byte);
        }
        self.high_water.fetch_max(depth + 1, Ordering::Relaxed);
        self.byte_high_water
            .fetch_max(self.bytes.load(Ordering::Relaxed), Ordering::Relaxed);
        Ok(())
    }

    pub(super) fn release(&self, bytes: usize, items: usize) {
        self.bytes.fetch_sub(bytes, Ordering::Relaxed);
        self.depth.fetch_sub(items, Ordering::Relaxed);
    }

    pub(super) fn lose(
        &self,
        value: v2_market_observation::RpiDepthLossLineage,
        cause: RpiDepthRecorderLossCause,
    ) {
        self.drops.fetch_add(1, Ordering::Relaxed);
        let lineage = RpiDepthRecorderLossLineage {
            cause,
            source_generation: value.source_generation,
            apply_ordinal: value.apply_ordinal,
            expected_previous_u: value.expected_previous_u,
            observed_pu: value.observed_pu,
            observed_first_u: value.observed_first_u,
            observed_final_u: value.observed_final_u,
            snapshot_update_id: value.snapshot_update_id,
            transport_receive_time_us: value.transport_receive_time_us,
            admission_time_us: value.admission_time_us,
        };
        let Ok(mut losses) = self.losses.try_lock() else {
            self.lineage_overflow.fetch_add(1, Ordering::Relaxed);
            return;
        };
        if losses.len() == self.config.loss_lineage_capacity {
            self.lineage_overflow.fetch_add(1, Ordering::Relaxed);
        } else {
            losses.push_back(lineage);
        }
    }

    pub(super) fn take_losses(&self) -> Result<Vec<RpiDepthRecorderLossLineage>, String> {
        Ok(self
            .losses
            .lock()
            .map_err(|_| "RPI loss lineage poisoned")?
            .drain(..)
            .collect())
    }

    pub(super) fn error(&self, reason: String) {
        self.failed.store(true, Ordering::Release);
        if let Ok(mut value) = self.last_error.lock() {
            *value = Some(reason);
        }
    }

    pub(super) fn add_segment(&self, rows: usize, charge: usize) {
        self.segments.fetch_add(1, Ordering::Relaxed);
        self.records.fetch_add(rows as u64, Ordering::Relaxed);
        self.release(charge, rows);
    }

    pub(super) fn mark_complete(&self) {
        self.complete.store(1, Ordering::Release);
    }

    pub(super) fn lineage_overflow(&self) -> u64 {
        self.lineage_overflow.load(Ordering::Relaxed)
    }

    pub(super) fn status(&self, sender: bool) -> RpiDepthRecorderStatus {
        let last_error = self
            .last_error
            .try_lock()
            .map(|value| value.clone())
            .unwrap_or_else(|_| Some("RPI recorder status contended".to_owned()));
        RpiDepthRecorderStatus {
            available: sender && last_error.is_none(),
            item_capacity: self.config.item_capacity,
            byte_capacity: self.config.byte_capacity,
            depth: self.depth.load(Ordering::Relaxed),
            high_water: self.high_water.load(Ordering::Relaxed),
            retained_bytes: self.bytes.load(Ordering::Relaxed),
            byte_high_water: self.byte_high_water.load(Ordering::Relaxed),
            drops: self.drops.load(Ordering::Relaxed),
            lineage_overflow: self.lineage_overflow.load(Ordering::Relaxed),
            segments: self.segments.load(Ordering::Relaxed),
            records: self.records.load(Ordering::Relaxed),
            complete: self.complete.load(Ordering::Acquire) == 1,
            last_error,
        }
    }

    pub(super) fn pressure(&self, sender: bool) -> RpiDepthRecorderPressure {
        RpiDepthRecorderPressure {
            available: sender && !self.failed.load(Ordering::Acquire),
            item_capacity: self.config.item_capacity,
            byte_capacity: self.config.byte_capacity,
            depth: self.depth.load(Ordering::Relaxed),
            high_water: self.high_water.load(Ordering::Relaxed),
            retained_bytes: self.bytes.load(Ordering::Relaxed),
            byte_high_water: self.byte_high_water.load(Ordering::Relaxed),
            drops: self.drops.load(Ordering::Relaxed),
            lineage_overflow: self.lineage_overflow.load(Ordering::Relaxed),
            segments: self.segments.load(Ordering::Relaxed),
            records: self.records.load(Ordering::Relaxed),
        }
    }
}
