use std::{
    net::{Shutdown, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) fn interruptible_backoff(cancelled: &AtomicBool, duration: Duration) -> bool {
    let mut remaining = duration;
    while !remaining.is_zero() && !cancelled.load(Ordering::Acquire) {
        let slice = remaining.min(Duration::from_millis(10));
        std::thread::sleep(slice);
        remaining = remaining.saturating_sub(slice);
    }
    !cancelled.load(Ordering::Acquire)
}

pub(crate) fn reconnect_backoff(configured: Duration, attempt: u32) -> Duration {
    configured
        .max(Duration::from_millis(500))
        .saturating_mul(1_u32 << attempt.min(6))
}

use super::contract::{RpiDepthError, RpiDepthErrorCode};

#[derive(Debug, Default)]
pub struct RpiSocketAbortRegistry {
    socket: Mutex<Option<TcpStream>>,
    active: AtomicU64,
    #[cfg(test)]
    phase_probe: std::sync::OnceLock<Arc<super::phase_probe::PhaseProbe>>,
}

#[cfg(test)]
impl RpiSocketAbortRegistry {
    pub(crate) fn enable_phase_probe(
        &self,
        origin: Instant,
    ) -> Arc<super::phase_probe::PhaseProbe> {
        let probe = Arc::new(super::phase_probe::PhaseProbe::new(origin));
        assert!(
            self.phase_probe.set(probe.clone()).is_ok(),
            "probe already enabled"
        );
        probe
    }
    pub(crate) fn mark_phase(&self, phase: super::phase_probe::Phase) {
        if let Some(probe) = self.phase_probe.get() {
            probe.mark(phase);
        }
    }
}

impl RpiSocketAbortRegistry {
    pub(crate) fn install(&self, socket: TcpStream) -> Result<(), RpiDepthError> {
        let mut current = self.socket.lock().map_err(|_| {
            RpiDepthError::new(RpiDepthErrorCode::Transport, "RPI abort registry poisoned")
        })?;
        if current.is_some() {
            return Err(RpiDepthError::new(
                RpiDepthErrorCode::Transport,
                "RPI abort registry already owns a socket",
            ));
        }
        *current = Some(socket);
        self.active.store(1, Ordering::Release);
        Ok(())
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut current) = self.socket.lock() {
            current.take();
        }
        self.active.store(0, Ordering::Release);
    }

    pub fn abort_current(&self) {
        if let Ok(current) = self.socket.lock()
            && let Some(socket) = current.as_ref()
        {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    #[must_use]
    pub fn active_count(&self) -> u64 {
        self.active.load(Ordering::Acquire)
    }
}

pub(crate) struct DeadlineWatchdog {
    disarm: Option<mpsc::Sender<()>>,
    join: Option<thread::JoinHandle<()>>,
}

impl DeadlineWatchdog {
    pub(crate) fn start(deadline: Instant, registry: Arc<RpiSocketAbortRegistry>) -> Self {
        let (disarm, receiver) = mpsc::channel();
        let join = thread::Builder::new()
            .name("v2-rpi-handshake-watchdog".to_owned())
            .spawn(move || {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if receiver.recv_timeout(remaining).is_err() {
                    #[cfg(test)]
                    registry.mark_phase(super::phase_probe::Phase::WatchdogAbortEnter);
                    registry.abort_current();
                    #[cfg(test)]
                    registry.mark_phase(super::phase_probe::Phase::WatchdogAbortExit);
                }
            })
            .expect("RPI watchdog must start");
        Self {
            disarm: Some(disarm),
            join: Some(join),
        }
    }

    pub(crate) fn disarm_and_join(mut self) {
        self.finish();
    }

    fn finish(&mut self) {
        if let Some(disarm) = self.disarm.take() {
            let _ = disarm.send(());
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for DeadlineWatchdog {
    fn drop(&mut self) {
        self.finish();
    }
}

pub(crate) fn remaining(deadline: Instant) -> Result<Duration, RpiDepthError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    (!remaining.is_zero()).then_some(remaining).ok_or_else(|| {
        RpiDepthError::new(
            RpiDepthErrorCode::Timeout,
            "RPI establishment deadline expired",
        )
    })
}
