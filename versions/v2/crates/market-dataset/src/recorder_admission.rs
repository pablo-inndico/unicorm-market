use std::{sync::atomic::Ordering, sync::mpsc::TrySendError, time::Instant};

use crate::{AsyncDatasetRecorder, DatasetRecord, recorder::RecorderCommand};

impl AsyncDatasetRecorder {
    /// Admit ordinary data without waiting. Rejected data is converted into a
    /// bounded loss command or, if even that lane is full, an overflow fact.
    pub fn try_record(&self, record: DatasetRecord) {
        let Some(sender) = self.sender.as_ref() else {
            self.drops.fetch_add(1, Ordering::Relaxed);
            self.loss_overflows.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let reserved_depth = self.reserve_depth();
        if reserved_depth > self.capacity.load(Ordering::Relaxed) {
            self.depth.fetch_sub(1, Ordering::Relaxed);
            self.drops.fetch_add(1, Ordering::Relaxed);
            self.enqueue_loss(record);
            return;
        }
        match sender.try_send(RecorderCommand::Record(Box::new(record), Instant::now())) {
            Ok(()) => self.observe_high_water(reserved_depth),
            Err(TrySendError::Full(command) | TrySendError::Disconnected(command)) => {
                self.depth.fetch_sub(1, Ordering::Relaxed);
                self.drops.fetch_add(1, Ordering::Relaxed);
                if let RecorderCommand::Record(record, _) = command {
                    self.enqueue_loss(*record);
                }
            }
        }
    }

    /// Admit an already-attributed loss marker through reserved physical
    /// headroom. `false` means ownership remains with the caller for retry.
    #[must_use]
    pub fn try_record_exact_loss(&self, record: DatasetRecord) -> bool {
        admit_exact_loss(self.sender.as_ref(), record)
    }

    fn enqueue_loss(&self, record: DatasetRecord) {
        let Some(sender) = self.sender.as_ref() else {
            self.loss_overflows.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let record = DatasetRecord::loss_marker_from_record(&record, "recorder-handoff", 1);
        if sender
            .try_send(RecorderCommand::Loss(Box::new(record), Instant::now()))
            .is_err()
        {
            self.loss_overflows.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn admit_exact_loss(
    sender: Option<&std::sync::mpsc::SyncSender<RecorderCommand>>,
    record: DatasetRecord,
) -> bool {
    sender.is_some_and(|sender| {
        sender
            .try_send(RecorderCommand::ExactLoss(Box::new(record), Instant::now()))
            .is_ok()
    })
}

#[cfg(test)]
#[path = "recorder_loss_admission_spec.rs"]
mod loss_admission_spec;

#[cfg(test)]
mod spec {
    use super::*;

    #[test]
    fn exact_loss_remains_caller_owned_when_physical_channel_is_full() {
        let (sender, _receiver) = std::sync::mpsc::sync_channel(1);
        let blocker = DatasetRecord::loss_marker("blocker", 1, "BTCUSDT", 1, 1, 1);
        sender
            .try_send(RecorderCommand::Loss(Box::new(blocker), Instant::now()))
            .unwrap();
        let exact = DatasetRecord::loss_marker("exact", 3, "BTCUSDT", 2, 1, 1);
        assert!(!admit_exact_loss(Some(&sender), exact));
    }
}
