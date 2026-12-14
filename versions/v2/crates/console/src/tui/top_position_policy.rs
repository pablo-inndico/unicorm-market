//! Optional bounded operator query, isolated from legacy market snapshot decoding.
use super::*;
use v2_runtime_core::TopPositionPolicyView;
// One monotonic deadline covers connection and every partial I/O/readiness wait.

pub(super) fn request(
    client: &UnixOperatorClient,
    deadline: std::time::Instant,
) -> Result<TopPositionPolicyView, String> {
    use mio::{Events, Interest, Poll, Token};
    use std::io::{ErrorKind, Read};
    use v2_runtime_core::TOP_POSITION_POLICY_WIRE_MAX_BYTES as MAX;
    remaining(deadline)?;
    let mut stream = mio::net::UnixStream::connect(&client.socket)
        .map_err(|e| format!("policy disconnected: {e}"))?;
    let mut poll = Poll::new().map_err(|e| e.to_string())?;
    poll.registry()
        .register(&mut stream, Token(0), Interest::WRITABLE)
        .map_err(|e| e.to_string())?;
    let mut events = Events::with_capacity(1);
    let command = b"TOP_POSITION_POLICY\n";
    let mut written = 0;
    let mut reading = false;
    let mut reply = Vec::with_capacity(MAX + 2);
    loop {
        remaining(deadline)?;
        if let Some(error) = stream.take_error().map_err(|e| e.to_string())? {
            return Err(format!("policy disconnected: {error}"));
        }
        let result = if written < command.len() {
            stream.write(&command[written..]).inspect(|&n| {
                written += n;
            })
        } else {
            if !reading {
                poll.registry()
                    .reregister(&mut stream, Token(0), Interest::READABLE)
                    .map_err(|e| e.to_string())?;
                reading = true;
            }
            let mut chunk = [0; 128];
            let limit = chunk.len().min((MAX + 2) - reply.len());
            stream.read(&mut chunk[..limit]).inspect(|&n| {
                reply.extend_from_slice(&chunk[..n]);
            })
        };
        remaining(deadline)?;
        match result {
            Ok(0) => return Err("incomplete policy reply".into()),
            Ok(_) => {
                if reading && reply.contains(&b'\n') {
                    return read_reply(std::io::Cursor::new(reply));
                }
                if reply.len() >= MAX + 2 {
                    return Err("oversized policy reply".into());
                }
                continue;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Err(format!("policy disconnected: {e}")),
        }
        let wait = remaining(deadline)?;
        match poll.poll(&mut events, Some(wait)) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("policy readiness unavailable: {e}")),
        }
    }
}
fn remaining(deadline: std::time::Instant) -> Result<Duration, String> {
    deadline
        .checked_duration_since(std::time::Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| "policy total deadline exceeded".into())
}

#[cfg(test)]
#[path = "../settings_top_position_spec.rs"]
mod spec;
fn read_reply(reader: impl std::io::Read) -> Result<TopPositionPolicyView, String> {
    use v2_runtime_core::{TOP_POSITION_POLICY_WIRE_MAX_BYTES as MAX, decode_top_position_policy};
    let mut wire = String::new();
    BufReader::new(reader.take((MAX + 2) as u64))
        .read_line(&mut wire)
        .map_err(|e| format!("policy read delayed/unavailable: {e}"))?;
    let body = wire.strip_suffix('\n').ok_or("incomplete policy reply")?;
    if body.len() > MAX {
        return Err("oversized policy reply".into());
    }
    if let Some(error) = body.strip_prefix("ERROR|") {
        return Err(error.to_owned());
    }
    decode_top_position_policy(body)
}
