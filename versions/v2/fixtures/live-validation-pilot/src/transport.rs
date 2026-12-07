//! Bounded external operator client, independent of the canonical runtime.
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::{path::Path, time::Duration};
pub const MAX_FRAME: usize = 256 * 1024;
pub fn read_frame(mut reader: impl Read) -> Result<String, &'static str> {
    let start = std::time::Instant::now();
    read_frame_at(&mut reader, || start.elapsed().as_micros() as u64)
}
/// Injected monotonic clock proves the single total request budget without sleeping.
pub fn read_frame_at(
    mut reader: impl Read,
    mut clock: impl FnMut() -> u64,
) -> Result<String, &'static str> {
    let start = clock();
    let mut bytes = Vec::with_capacity(4096);
    let mut block = [0u8; 4096];
    loop {
        if clock().saturating_sub(start) >= 100_000 {
            return Err("TRANSPORT_DEADLINE");
        }
        let n = reader.read(&mut block).map_err(|_| "TRANSPORT_READ")?;
        if clock().saturating_sub(start) >= 100_000 {
            return Err("TRANSPORT_DEADLINE");
        }
        if n == 0 {
            return Err("INCOMPLETE_FRAME");
        }
        let end = block[..n].iter().position(|b| *b == b'\n');
        let count = end.unwrap_or(n);
        if bytes.len().saturating_add(count) > MAX_FRAME {
            return Err("FRAME_BUDGET");
        }
        bytes.extend_from_slice(&block[..count]);
        if end.is_some() {
            break;
        }
    }
    let s = String::from_utf8(bytes).map_err(|_| "INVALID_UTF8")?;
    if s.starts_with("ERROR|") {
        return Err("OPERATOR_REJECTED");
    }
    Ok(s)
}
pub fn request(path: &Path, command: &str) -> Result<String, &'static str> {
    let mut stream = UnixStream::connect(path).map_err(|_| "TRANSPORT_CONNECT")?;
    stream
        .set_read_timeout(Some(Duration::from_millis(100)))
        .map_err(|_| "TRANSPORT_TIMEOUT")?;
    stream
        .set_write_timeout(Some(Duration::from_millis(100)))
        .map_err(|_| "TRANSPORT_TIMEOUT")?;
    stream
        .write_all(format!("{command}\n").as_bytes())
        .map_err(|_| "TRANSPORT_WRITE")?;
    read_frame(stream)
}
