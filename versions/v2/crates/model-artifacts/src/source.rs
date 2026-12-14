//! One bounded byte-source port for optional artifact adapters, never inference.
use std::{
    io::{Cursor, Read},
    mem::size_of,
};
/// Implementors declare all retained heap/native storage; reading occurs ONLY in the loader.
pub trait ArtifactByteReader: Read + Send + 'static {
    fn requested_owned_bytes(&self) -> Option<usize>;
}
impl ArtifactByteReader for Cursor<Vec<u8>> {
    fn requested_owned_bytes(&self) -> Option<usize> {
        size_of::<Self>().checked_add(self.get_ref().capacity())
    }
}

/// Check cancellation/deadline between reads, including repeated Interrupted errors.
pub(crate) fn read_artifact<R: Read>(
    mut reader: R,
    cancelled: &std::sync::atomic::AtomicBool,
    deadline: std::time::Instant,
) -> Result<Vec<u8>, v2_analysis_contracts::ArtifactError> {
    use std::{io::ErrorKind, sync::atomic::Ordering, time::Instant};
    use v2_analysis_contracts::{ArtifactError, InputReason, MAX_ARTIFACT_BYTES};
    let mut data = Vec::with_capacity(MAX_ARTIFACT_BYTES + 1);
    let mut chunk = [0u8; 8192];
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(ArtifactError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(ArtifactError::TimedOut);
        }
        let count = chunk.len().min(MAX_ARTIFACT_BYTES + 1 - data.len());
        match reader.read(&mut chunk[..count]) {
            Ok(0) => return Ok(data),
            Ok(n) => {
                data.extend_from_slice(&chunk[..n]);
                if data.len() > MAX_ARTIFACT_BYTES {
                    return Err(InputReason::Capacity.into());
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(ArtifactError::Io),
        }
    }
}
#[cfg(test)]
mod spec {
    use super::*;
    use std::{
        io,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };
    use v2_analysis_contracts::ArtifactError;
    #[test]
    fn source_deadline_and_interruption_are_cooperatively_bounded() {
        let cancelled = AtomicBool::new(false);
        assert!(matches!(
            read_artifact(
                Cursor::new(vec![1]),
                &cancelled,
                Instant::now() - Duration::from_nanos(1)
            ),
            Err(ArtifactError::TimedOut)
        ));
        struct Interrupted(Arc<AtomicBool>);
        impl Read for Interrupted {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                self.0.store(true, Ordering::Release);
                Err(io::ErrorKind::Interrupted.into())
            }
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        assert!(matches!(
            read_artifact(
                Interrupted(cancelled.clone()),
                &cancelled,
                Instant::now() + Duration::from_secs(1)
            ),
            Err(ArtifactError::Cancelled)
        ));
    }
}
