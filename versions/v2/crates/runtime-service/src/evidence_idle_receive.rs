//! Idle recorder metadata refresh stays inside the existing background worker.
use std::{
    sync::mpsc::{Receiver, RecvError, RecvTimeoutError},
    time::Duration,
};

// Wake policy only: native status collection can take longer than this interval.
const IDLE_RECORDER_STATUS_WAKE_US: u64 = 100_000;

#[cfg(any(test, not(feature = "direction-measure")))]
pub(super) fn receive<T>(
    receiver: &Receiver<T>,
    mut refresh: impl FnMut(),
) -> Result<T, RecvError> {
    receive_timed(
        receiver,
        || {
            refresh();
            None
        },
        None,
    )
}

pub(super) fn receive_timed<T>(
    receiver: &Receiver<T>,
    mut refresh: impl FnMut() -> Option<Duration>,
    mut until: Option<Duration>,
) -> Result<T, RecvError> {
    let period = Duration::from_micros(IDLE_RECORDER_STATUS_WAKE_US);
    loop {
        match receiver.recv_timeout(until.map_or(period, |d| d.min(period))) {
            Ok(command) => return Ok(command),
            Err(RecvTimeoutError::Timeout) => until = refresh(),
            Err(RecvTimeoutError::Disconnected) => return Err(RecvError),
        }
    }
}

/// Release the optional merge at its own deadline even during complete source silence.
#[cfg(feature = "direction-measure")]
pub(super) fn receive_measuring<T>(
    receiver: &Receiver<T>,
    direction: &mut Option<crate::direction_owner::DirectionOwner>,
    mut refresh: impl FnMut(),
) -> Result<T, RecvError> {
    let until = direction.as_ref().and_then(|owner| owner.wait_for_order());
    receive_timed(
        receiver,
        || {
            refresh();
            let owner = direction.as_mut()?;
            owner.flush_due();
            if owner.wait_for_order().is_none() {
                owner.idle_now();
            }
            owner.wait_for_order()
        },
        until,
    )
}

#[cfg(test)]
#[path = "evidence_idle_receive_spec.rs"]
mod spec;
