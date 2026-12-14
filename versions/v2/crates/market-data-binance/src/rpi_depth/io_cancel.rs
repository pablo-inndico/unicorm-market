//! Interrupt external I/O without adding an OS thread or a hot-path timer.
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub(super) async fn until_cancelled(cancelled: &AtomicBool) {
    while !cancelled.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
