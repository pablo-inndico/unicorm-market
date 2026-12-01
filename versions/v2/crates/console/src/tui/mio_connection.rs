//! Unix readiness adapter; no resolver, listener, worker thread or blocking fallback.
use super::exchange::{NonblockingIo, Ready};
use mio::{Events, Interest, Poll, Token};
use std::{
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};
pub(super) struct MioConnection {
    stream: mio::net::UnixStream,
    poll: Poll,
    events: Events,
    mode: Ready,
}
impl MioConnection {
    pub(super) fn connect(path: &Path) -> io::Result<Self> {
        Self::new(mio::net::UnixStream::connect(path)?)
    }
    fn new(mut stream: mio::net::UnixStream) -> io::Result<Self> {
        let poll = Poll::new()?;
        poll.registry()
            .register(&mut stream, Token(0), Interest::WRITABLE)?;
        Ok(Self {
            stream,
            poll,
            events: Events::with_capacity(1),
            mode: Ready::Write,
        })
    }
}
impl NonblockingIo for MioConnection {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.write(bytes)
    }
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.stream.read(bytes)
    }
    fn error(&mut self) -> io::Result<Option<io::Error>> {
        self.stream.take_error()
    }
    fn wait(&mut self, mode: Ready, remaining: Duration) -> io::Result<()> {
        if self.mode != mode {
            let interest = if mode == Ready::Read {
                Interest::READABLE
            } else {
                Interest::WRITABLE
            };
            self.poll
                .registry()
                .reregister(&mut self.stream, Token(0), interest)?;
            self.mode = mode;
        }
        self.poll.poll(&mut self.events, Some(remaining))
    }
}
#[cfg(test)]
mod spec {
    use super::*;
    #[test]
    fn unnamed_socketpair_runs_actual_mio_framing_and_readiness() {
        let (a, mut b) =
            std::os::unix::net::UnixStream::pair().expect("local socketpair unavailable");
        a.set_nonblocking(true).unwrap();
        b.set_nonblocking(true).unwrap();
        let mut io = MioConnection::new(mio::net::UnixStream::from_std(a)).unwrap();
        io.wait(Ready::Read, Duration::ZERO).unwrap();
        b.write_all(b"reply\r\n").unwrap();
        let result = super::super::exchange::drive(
            &mut io,
            b"SNAPSHOT\n",
            32,
            std::time::Instant::now() + Duration::from_secs(2),
            std::time::Instant::now,
        );
        assert_eq!(result, Ok("reply".into()));
        let mut command = [0; 9];
        b.read_exact(&mut command).unwrap();
        assert_eq!(&command, b"SNAPSHOT\n");
    }
}
