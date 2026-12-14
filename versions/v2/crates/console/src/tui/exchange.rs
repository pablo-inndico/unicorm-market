//! Bounded ordinary operator framing; one query and one monotonic budget.
use super::mio_connection::MioConnection;
use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

pub(super) const MAX_REPLY_BYTES: usize = 1_048_576;
pub(super) const QUERY_BUDGET: Duration = Duration::from_millis(100);
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Ready {
    Write,
    Read,
}
pub(super) trait NonblockingIo {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize>;
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize>;
    fn wait(&mut self, mode: Ready, remaining: Duration) -> io::Result<()>;
    fn error(&mut self) -> io::Result<Option<io::Error>> {
        Ok(None)
    }
}
pub(super) fn remaining(deadline: Instant, now: Instant) -> Result<Duration, String> {
    deadline
        .checked_duration_since(now)
        .filter(|x| !x.is_zero())
        .ok_or_else(|| "operator total deadline exceeded".into())
}
pub(super) fn request(path: &Path, command: &str, deadline: Instant) -> Result<String, String> {
    remaining(deadline, Instant::now())?;
    let mut connection = MioConnection::connect(path)
        .map_err(|e| format!("operator connection unavailable: {e}"))?;
    let command = format!("{command}\n");
    drive(
        &mut connection,
        command.as_bytes(),
        MAX_REPLY_BYTES,
        deadline,
        Instant::now,
    )
}
/// One complete first-line response. Every operation consumes the original deadline.
pub(super) fn drive(
    io: &mut impl NonblockingIo,
    command: &[u8],
    limit: usize,
    deadline: Instant,
    mut now: impl FnMut() -> Instant,
) -> Result<String, String> {
    let framed_limit = limit
        .checked_add(2)
        .ok_or("unsupported operator reply limit")?;
    let mut written = 0;
    let mut reply = Vec::with_capacity(4096.min(framed_limit));
    loop {
        remaining(deadline, now())?;
        let error = io.error().map_err(|e| e.to_string())?;
        remaining(deadline, now())?;
        if let Some(error) = error {
            return Err(error.to_string());
        }
        let reading = written == command.len();
        let mode = if reading { Ready::Read } else { Ready::Write };
        let result = if reading {
            let mut bytes = [0; 4096];
            let room = framed_limit.saturating_sub(reply.len()).min(bytes.len());
            if room == 0 {
                return Err("oversized operator reply".into());
            }
            io.read(&mut bytes[..room])
                .inspect(|&n| reply.extend_from_slice(&bytes[..n]))
        } else {
            io.write(&command[written..]).inspect(|&n| written += n)
        };
        remaining(deadline, now())?;
        match result {
            Ok(0) => return Err("incomplete operator exchange".into()),
            Ok(_) => {
                if reading {
                    if let Some(end) = reply.iter().position(|&b| b == b'\n') {
                        let body = end - usize::from(end > 0 && reply[end - 1] == b'\r');
                        if body > limit {
                            return Err("oversized operator reply".into());
                        }
                        reply.truncate(body);
                        return String::from_utf8(reply)
                            .map_err(|_| "invalid operator response UTF-8".into());
                    }
                    if reply.len() > limit
                        && (reply.len() != limit + 1 || reply.last() != Some(&b'\r'))
                    {
                        return Err("oversized operator reply".into());
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                let wait = remaining(deadline, now())?;
                let result = io.wait(mode, wait);
                remaining(deadline, now())?;
                match result {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(format!("operator readiness unavailable: {e}")),
                }
            }
            Err(e) => return Err(format!("operator exchange unavailable: {e}")),
        }
    }
}
#[cfg(test)]
#[path = "exchange_spec.rs"]
mod spec;
