//! Idle recorder metadata refresh stays inside the existing background worker.
use std::{
    sync::mpsc::{Receiver, RecvError, RecvTimeoutError},
    time::Duration,
};

// Wake policy only: native status collection can take longer than this interval.
const IDLE_RECORDER_STATUS_WAKE_US: u64 = 100_000;

pub(super) fn receive<T>(
    receiver: &Receiver<T>,
    mut refresh: impl FnMut(),
) -> Result<T, RecvError> {
    loop {
        match receiver.recv_timeout(Duration::from_micros(IDLE_RECORDER_STATUS_WAKE_US)) {
            Ok(command) => return Ok(command),
            Err(RecvTimeoutError::Timeout) => refresh(),
            Err(RecvTimeoutError::Disconnected) => return Err(RecvError),
        }
    }
}

#[cfg(test)]
#[path = "evidence_idle_receive_spec.rs"]
mod spec;
