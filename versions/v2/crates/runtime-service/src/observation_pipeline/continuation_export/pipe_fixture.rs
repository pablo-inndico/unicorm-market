#![cfg(test)]
//! TEST-only frame boundaries and post-exec owned pipe support, never a sink.
use std::{
    fs::File,
    io::{Read, Write},
    os::fd::{AsRawFd, FromRawFd},
    time::{Duration, Instant},
};
use v2_market_dataset::continuation::CandidateWriter;

const RETAINED_LIMIT: usize = 4 * 1024 * 1024;
pub(super) const PREFIX_DRAIN_LIMIT: usize = 64 * 1024;

/// A sampled outstanding frame, not an OS thread-state observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Witness {
    pub accepted: usize,
    pub buffered: usize,
    pub frame: (usize, usize),
}
enum ReadStep {
    Data(usize),
    Pending,
    Eof,
}

/// All descriptor creation happens inside the owned post-exec native fixture.
pub(super) struct Pipe {
    reader: Option<File>,
    writer: Option<File>,
    observer: Option<File>,
    pub data: Vec<u8>,
    pub calibrated: usize,
    pub emergency: bool,
    eof: bool,
}
fn system_error(operation: &str) -> String {
    format!("{operation}: {}", std::io::Error::last_os_error())
}
fn flags(
    file: &File,
    get: libc::c_int,
    set: libc::c_int,
    value: libc::c_int,
) -> Result<(), String> {
    // SAFETY: fd is borrowed from its live unique File; fcntl takes integer flags.
    let old = unsafe { libc::fcntl(file.as_raw_fd(), get) };
    if old < 0 || unsafe { libc::fcntl(file.as_raw_fd(), set, old | value) } < 0 {
        return Err(system_error("pipe flags"));
    }
    Ok(())
}
impl Pipe {
    pub fn new() -> Result<Self, String> {
        if std::env::var("V2_LOAD_PROCESS_CHILD").as_deref() != Ok("1")
            || std::env::var_os("V2_LOAD_PROCESS_PROOF").is_none()
        {
            return Err("pipe descriptors require the owned post-exec fixture".into());
        }
        let mut fd = [-1; 2];
        // SAFETY: pipe receives exactly two writable descriptor slots.
        if unsafe { libc::pipe(fd.as_mut_ptr()) } != 0 {
            return Err(system_error("pipe"));
        }
        // SAFETY: successful pipe returned two distinct owned descriptors.
        let reader = unsafe { File::from_raw_fd(fd[0]) };
        let writer = unsafe { File::from_raw_fd(fd[1]) };
        let mut pipe = Self {
            reader: Some(reader),
            writer: Some(writer),
            observer: None,
            data: Vec::with_capacity(RETAINED_LIMIT),
            calibrated: 0,
            emergency: false,
            eof: false,
        };
        for file in [pipe.reader.as_ref().unwrap(), pipe.writer.as_ref().unwrap()] {
            flags(file, libc::F_GETFD, libc::F_SETFD, libc::FD_CLOEXEC)?;
            flags(file, libc::F_GETFL, libc::F_SETFL, libc::O_NONBLOCK)?;
        }
        let mut scratch = [0xa5; 4096];
        loop {
            match pipe.writer.as_mut().unwrap().write(&scratch) {
                Ok(0) => return Err("zero-byte pipe calibration".into()),
                Ok(n) => {
                    pipe.calibrated = pipe
                        .calibrated
                        .checked_add(n)
                        .ok_or("pipe calibration overflow")?;
                    if pipe.calibrated > 1024 * 1024 {
                        return Err("unsupported pipe calibration capacity".into());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(format!("pipe calibration write: {e}")),
            }
        }
        if pipe.calibrated == 0 {
            return Err("empty pipe calibration".into());
        }
        let mut drained = 0;
        while drained < pipe.calibrated {
            let n = pipe
                .reader
                .as_mut()
                .unwrap()
                .read(&mut scratch)
                .map_err(|e| format!("pipe calibration drain: {e}"))?;
            if n == 0 || scratch[..n].iter().any(|b| *b != 0xa5) {
                return Err("invalid pipe calibration bytes".into());
            }
            drained += n;
        }
        if drained != pipe.calibrated || pipe.available()? != 0 {
            return Err("pipe calibration was not fully drained".into());
        }
        let writer = pipe.writer.as_ref().unwrap();
        // SAFETY: same live File identity; clear only the nonblocking status bit.
        let old = unsafe { libc::fcntl(writer.as_raw_fd(), libc::F_GETFL) };
        if old < 0
            || unsafe { libc::fcntl(writer.as_raw_fd(), libc::F_SETFL, old & !libc::O_NONBLOCK) }
                < 0
        {
            return Err(system_error("restore blocking writer"));
        }
        let observer = writer.try_clone().map_err(|e| e.to_string())?;
        flags(&observer, libc::F_GETFD, libc::F_SETFD, libc::FD_CLOEXEC)?;
        pipe.observer = Some(observer);
        Ok(pipe)
    }
    pub fn take_writer(&mut self) -> Result<File, String> {
        self.writer
            .take()
            .ok_or("pipe writer already transferred".into())
    }
    pub fn available(&self) -> Result<usize, String> {
        let file = self.reader.as_ref().ok_or("pipe reader closed")?;
        let mut n: libc::c_int = 0;
        // SAFETY: live owned read descriptor and correctly sized writable count.
        if unsafe { libc::ioctl(file.as_raw_fd(), libc::FIONREAD, &mut n) } < 0 || n < 0 {
            return Err(system_error("pipe FIONREAD"));
        }
        Ok(n as usize)
    }
    pub fn witness(&self, layout: &FrameLayout) -> Result<Option<Witness>, String> {
        let before = self.available()?;
        let file = self.observer.as_ref().ok_or("pipe observer closed")?;
        let mut p = libc::pollfd {
            fd: file.as_raw_fd(),
            events: libc::POLLOUT,
            revents: 0,
        };
        // SAFETY: one initialized pollfd borrowing the owned observer identity.
        if unsafe { libc::poll(&mut p, 1, 0) } < 0 {
            return Err(system_error("pipe poll"));
        }
        if p.revents & !libc::POLLOUT != 0 {
            return Err(format!("invalid pipe poll flags: {}", p.revents));
        }
        let after = self.available()?;
        if before != after || after == 0 || p.revents & libc::POLLOUT != 0 {
            return Ok(None);
        }
        let accepted = self
            .data
            .len()
            .checked_add(after)
            .ok_or("pipe accepted-byte overflow")?;
        Ok(layout.position(accepted).map(|frame| Witness {
            accepted,
            buffered: after,
            frame,
        }))
    }
    fn read_some(&mut self, limit: usize) -> Result<ReadStep, String> {
        let mut chunk = [0; 16384];
        let size = limit.min(chunk.len());
        if size == 0 {
            return Err("zero pipe read allowance".into());
        }
        match self
            .reader
            .as_mut()
            .ok_or("pipe reader closed")?
            .read(&mut chunk[..size])
        {
            Ok(0) => {
                self.eof = true;
                Ok(ReadStep::Eof)
            }
            Ok(n) => {
                if self
                    .data
                    .len()
                    .checked_add(n)
                    .is_none_or(|len| len > RETAINED_LIMIT)
                {
                    return Err("pipe evidence exceeds retained-byte cap".into());
                }
                self.data.extend_from_slice(&chunk[..n]);
                Ok(ReadStep::Data(n))
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(ReadStep::Pending),
            Err(e) => Err(format!("pipe evidence read: {e}")),
        }
    }
    pub fn drain_prefix_page(&mut self) -> Result<(), String> {
        let remaining = PREFIX_DRAIN_LIMIT
            .checked_sub(self.data.len())
            .ok_or("pre-witness drain exceeded cap")?;
        match self.read_some(remaining.min(4096))? {
            ReadStep::Data(n) if n > 0 => Ok(()),
            ReadStep::Pending => Ok(()),
            _ => Err("writer closed before backpressure witness".into()),
        }
    }
    pub fn drain_to_eof(&mut self, deadline: Instant) -> Result<(), String> {
        drop(self.observer.take());
        drop(self.writer.take());
        while !self.eof {
            if Instant::now() >= deadline {
                return Err("pipe EOF/drain deadline".into());
            }
            match self.read_some(16384)? {
                ReadStep::Pending => std::thread::sleep(Duration::from_millis(1)),
                ReadStep::Data(_) | ReadStep::Eof => {}
            }
        }
        Ok(())
    }
    pub fn emergency_release(&mut self) {
        self.emergency = true;
        drop(self.observer.take());
        drop(self.writer.take());
        drop(self.reader.take());
    }
    pub fn adapter_control(&self) -> Result<(), String> {
        if self.available()? != 0 || !self.data.is_empty() {
            return Err("calibration leaked into actual stream".into());
        }
        let writer = self.writer.as_ref().ok_or("missing initial writer")?;
        // SAFETY: read-only query of a live owned descriptor.
        let value = unsafe { libc::fcntl(writer.as_raw_fd(), libc::F_GETFL) };
        if value < 0 || value & libc::O_NONBLOCK != 0 {
            return Err("fixture writer is not blocking".into());
        }
        Ok(())
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        // Last-resort endpoint release precedes the outer retained Fixture Drop.
        drop(self.observer.take());
        drop(self.writer.take());
        drop(self.reader.take());
    }
}

/// Exact frame boundaries for this finite proof; excludes original File prefix.
#[derive(Debug)]
pub(super) struct FrameLayout {
    ranges: Vec<(usize, usize)>,
    pub end: usize,
}
impl FrameLayout {
    pub fn new(states: [usize; 4], rows: usize) -> Result<Self, String> {
        if rows == 0 || rows > 262_144 || states.iter().any(|n| !(55..=16384).contains(n)) {
            return Err("unsupported actual frame layout".into());
        }
        let mut sizes = states.to_vec();
        let mut remaining = rows;
        while remaining > 0 {
            let batch = remaining.min(CandidateWriter::MAX_ROWS_PER_FRAME);
            sizes.push(
                batch
                    .checked_mul(32)
                    .and_then(|n| n.checked_add(54))
                    .ok_or("row frame overflow")?,
            );
            remaining -= batch;
        }
        sizes.push(106);
        let mut end: usize = 0;
        let mut ranges = Vec::with_capacity(sizes.len());
        for size in sizes {
            let next = end.checked_add(size).ok_or("frame stream overflow")?;
            ranges.push((end, next));
            end = next;
        }
        Ok(Self { ranges, end })
    }
    pub fn position(&self, accepted: usize) -> Option<(usize, usize)> {
        self.ranges
            .iter()
            .copied()
            .find(|(start, end)| accepted > *start && accepted < *end)
    }
}

#[test]
fn layout_uses_strict_actual_frame_interiors_including_short_final_row() {
    let layout = FrameLayout::new([100, 101, 102, 103], 511).unwrap();
    assert_eq!(layout.end, 16972);
    for boundary in [0, 100, 201, 303, 406, 16780, 16866, 16972] {
        assert_eq!(
            layout.position(boundary),
            None,
            "accepted frame boundary is not backpressure evidence"
        );
    }
    assert_eq!(layout.position(1), Some((0, 100)));
    assert_eq!(layout.position(16779), Some((406, 16780)));
    assert_eq!(layout.position(16781), Some((16780, 16866)));
    assert_eq!(layout.position(16900), Some((16866, 16972)));
    assert_eq!(layout.position(16973), None);
}
#[test]
fn layout_rejects_unsupported_state_widths_and_retained_ranges() {
    for states in [
        [54, 100, 100, 100],
        [16385, 100, 100, 100],
        [usize::MAX, 100, 100, 100],
    ] {
        assert!(FrameLayout::new(states, 65536).is_err());
    }
    for rows in [0, 262145, usize::MAX] {
        assert!(FrameLayout::new([100; 4], rows).is_err());
    }
}
#[test]
fn layout_bounds_supported_profile_without_reducing_retention() {
    let layout = FrameLayout::new([16384; 4], 262144).unwrap();
    // Independent wire totals: four complete maximum states + all row words,
    //515 row envelopes and one106-byte End frame.
    assert_eq!(layout.end, 4 * 16384 + 262144 * 32 + 515 * 54 + 106);
    assert_eq!(CandidateWriter::MAX_ROWS_PER_FRAME, 510);
}
