//! The evidence vector of the run, one line every ten seconds of
//! exchange time, appended beside the warmth as `evidence.log`, off the
//! worker. It keeps the readings the direction records do not carry (the
//! level map, the pulled depth, the range, the stretch) for fitting the
//! conviction's weights on later days (`level-map-conviction` task 4.1).
//! Derived readings only: no book snapshot, no trade. The depth at rest
//! around the price (`direction-host::resting_depth`) and the forced closes
//! (`direction-host::forced_closes`) are added here only.
//!
//! Format: `<exchange_us> <mid> name=value;name=value...`, one instant
//! per line; a line is written whole or not at all by one thread.
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};

/// One line every this much exchange time.
const PERIOD_US: u64 = 10_000_000;

/// The appending end: lines are dropped, never waited for, if the
/// writer falls behind.
pub(crate) struct EvidenceLog {
    send: SyncSender<String>,
    next_us: u64,
}

/// The log beside the warmth at `warm`.
pub(crate) fn path_beside(warm: &Path) -> PathBuf {
    warm.with_file_name("evidence.log")
}

/// One line of the log.
pub(crate) fn line(at_us: u64, mid: Option<f64>, vector: &[v2_direction_host::Reading]) -> String {
    let readings: Vec<String> = vector
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let mid = mid.map_or_else(|| "-".to_owned(), |mid| mid.to_string());
    format!("{at_us} {mid} {}\n", readings.join(";"))
}

impl EvidenceLog {
    /// A writer thread appending to `path`.
    pub(crate) fn spawn(path: PathBuf) -> std::io::Result<Self> {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;
        let (send, receive) = sync_channel::<String>(64);
        std::thread::Builder::new()
            .name("evidence-log".into())
            .spawn(move || {
                for text in receive {
                    if let Err(error) = file.write_all(text.as_bytes()) {
                        eprintln!("evidence log not written at {}: {error}", path.display());
                        return;
                    }
                }
            })?;
        Ok(Self { send, next_us: 0 })
    }

    /// Whether a line is owed at `at_us`.
    pub(crate) const fn due(&self, at_us: u64) -> bool {
        at_us >= self.next_us
    }

    /// Hands the line of `at_us` to the writer when a period passed;
    /// `false` once the writer is gone.
    pub(crate) fn offer(
        &mut self,
        at_us: u64,
        mid: Option<f64>,
        vector: &[v2_direction_host::Reading],
    ) -> bool {
        if !self.due(at_us) {
            return true;
        }
        self.next_us = at_us.saturating_add(PERIOD_US);
        !matches!(
            self.send.try_send(line(at_us, mid, vector)),
            Err(TrySendError::Disconnected(_))
        )
    }
}

#[cfg(test)]
mod spec {
    use super::{EvidenceLog, line, path_beside};

    #[test]
    fn a_line_holds_the_instant_the_mid_and_every_reading() {
        let text = line(7, Some(100.5), &[("floor", 0.5), ("thesis", -1.0)]);
        assert_eq!(text, "7 100.5 floor=0.5;thesis=-1\n");
        assert_eq!(line(7, None, &[]), "7 - \n");
        let warm = std::path::Path::new("/run/direction.warm");
        assert_eq!(path_beside(warm), std::path::Path::new("/run/evidence.log"));
    }

    #[test]
    fn lines_are_appended_one_period_apart() {
        let folder = std::env::temp_dir().join(format!("evidence-log-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("evidence.log");
        let _ = std::fs::remove_file(&path);
        let mut log = EvidenceLog::spawn(path.clone()).unwrap();
        assert!(log.offer(0, Some(1.0), &[("a", 1.0)]));
        assert!(
            log.offer(5_000_000, Some(1.0), &[("a", 2.0)]),
            "inside the period"
        );
        assert!(log.offer(10_000_000, Some(1.0), &[("a", 3.0)]));
        drop(log);
        std::thread::sleep(std::time::Duration::from_millis(100));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "0 1 a=1\n10000000 1 a=3\n");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
