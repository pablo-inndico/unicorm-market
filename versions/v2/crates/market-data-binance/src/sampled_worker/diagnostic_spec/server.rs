//! One real loopback server with native ownership retained before fallible work.
use super::{Phase, Recorder};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
const BUDGET: Duration = Duration::from_secs(5);
const IO_WAIT: Duration = Duration::from_millis(20);
const RESPONSE: &[u8] = b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 600\r\nContent-Length: 7\r\nConnection: close\r\n\r\nlimited";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Failure {
    Io(io::ErrorKind),
    HeaderTooLarge,
    Incomplete,
    Deadline,
    Panicked,
    NoHandle,
}
pub(super) struct Bound {
    listener: TcpListener,
    pub address: SocketAddr,
}
pub(super) struct Server {
    stop: Arc<AtomicBool>,
    waits: Arc<[AtomicBool; 3]>,
    join: Option<JoinHandle<Result<(), Failure>>>,
    result: Option<Result<(), Failure>>,
    pub joined: Arc<AtomicBool>,
}
impl Bound {
    pub(super) fn bind() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        Ok(Self { listener, address })
    }
    pub(super) fn start(
        self,
        recorder: Arc<Recorder>,
        after_spawn: impl FnOnce(&Server),
    ) -> io::Result<Server> {
        let mut owned = Server {
            stop: Arc::new(AtomicBool::new(false)),
            waits: Arc::new(std::array::from_fn(|_| AtomicBool::new(false))),
            join: None,
            result: None,
            joined: Arc::new(AtomicBool::new(false)),
        };
        let stop = owned.stop.clone();
        let waits = owned.waits.clone();
        let deadline = Instant::now() + BUDGET;
        owned.join = Some(
            thread::Builder::new()
                .name("v2-http-phase-fixture".into())
                .spawn(move || {
                    let outcome = serve(self.listener, &stop, deadline, &recorder, &waits);
                    recorder.note_at(Phase::ServerExit, Instant::now());
                    outcome
                })?,
        );
        after_spawn(&owned);
        Ok(owned)
    }
}
impl Server {
    pub(super) fn finish(&mut self) -> Result<(), Failure> {
        if let Some(result) = self.result {
            return result;
        }
        self.stop.store(true, Ordering::Release);
        let Some(join) = self.join.take() else {
            return Err(Failure::NoHandle);
        };
        join.thread().unpark();
        let result = join.join().unwrap_or(Err(Failure::Panicked));
        self.result = Some(result);
        self.joined.store(true, Ordering::Release);
        result
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
fn ready(stop: &AtomicBool, deadline: Instant) -> Result<bool, Failure> {
    if stop.load(Ordering::Acquire) {
        return Ok(false);
    }
    if Instant::now() >= deadline {
        return Err(Failure::Deadline);
    }
    Ok(true)
}
fn serve(
    listener: TcpListener,
    stop: &AtomicBool,
    deadline: Instant,
    r: &Recorder,
    waits: &[AtomicBool; 3],
) -> Result<(), Failure> {
    let mut stream = loop {
        if !ready(stop, deadline)? {
            return Ok(());
        }
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                waits[0].store(true, Ordering::Release);
                thread::park_timeout(Duration::from_millis(1))
            }
            Err(e) => return Err(Failure::Io(e.kind())),
        }
    };
    r.note_at(Phase::ServerAccept, Instant::now());
    stream
        .set_read_timeout(Some(IO_WAIT))
        .map_err(|e| Failure::Io(e.kind()))?;
    stream
        .set_write_timeout(Some(IO_WAIT))
        .map_err(|e| Failure::Io(e.kind()))?;
    let mut header = [0; 8192];
    let mut len: usize = 0;
    loop {
        if !ready(stop, deadline)? {
            return Ok(());
        }
        if len == header.len() {
            return Err(Failure::HeaderTooLarge);
        }
        let search_from = len.saturating_sub(3);
        waits[1].store(true, Ordering::Release);
        let read = stream.read(&mut header[len..]);
        waits[2].store(true, Ordering::Release);
        match read {
            Ok(0) => return Err(Failure::Incomplete),
            Ok(n) => {
                len += n;
                if header[search_from..len]
                    .windows(4)
                    .any(|v| v == b"\r\n\r\n")
                {
                    break;
                }
            }
            Err(e) if retry(e.kind()) => continue,
            Err(e) => return Err(Failure::Io(e.kind())),
        }
    }
    r.note_at(Phase::ServerHeaders, Instant::now());
    let mut sent = 0;
    while sent < RESPONSE.len() {
        if !ready(stop, deadline)? {
            return Ok(());
        }
        match stream.write(&RESPONSE[sent..]) {
            Ok(0) => return Err(Failure::Io(io::ErrorKind::WriteZero)),
            Ok(n) => sent += n,
            Err(e) if retry(e.kind()) => continue,
            Err(e) => return Err(Failure::Io(e.kind())),
        }
    }
    r.note_at(Phase::ServerReply, Instant::now());
    Ok(())
}
fn retry(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

fn local() -> (Bound, Arc<Recorder>) {
    let bound = Bound::bind().unwrap();
    let mut request = super::request();
    request.url = format!("http://{}/sample", bound.address);
    let r = Arc::new(Recorder::new(Instant::now(), &request).unwrap());
    (bound, r)
}

#[test]
fn stop_waiting_for_accept_and_headers_joins_the_actual_native_thread() {
    for accepted in [false, true] {
        let (bound, r) = local();
        let address = bound.address;
        let mut server = bound.start(r.clone(), |_| {}).unwrap();
        let stream =
            accepted.then(|| TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap());
        let phase = usize::from(accepted);
        let until = Instant::now() + Duration::from_secs(2);
        while !server.waits[phase].load(Ordering::Acquire) && Instant::now() < until {
            thread::yield_now();
        }
        let committed = server.waits[phase].load(Ordering::Acquire);
        let result = server.finish();
        assert!(server.joined.load(Ordering::Acquire));
        assert!(r.present(Phase::ServerExit));
        assert!(committed, "stop must follow the actual accept/read path");
        assert!(!accepted || server.waits[2].load(Ordering::Acquire));
        assert_eq!(
            result,
            Ok(()),
            "requested cleanup is not a protocol failure"
        );
        assert!(
            !r.snapshot().complete(),
            "server control is not an HTTP request proof"
        );
        drop(stream);
    }
}

#[test]
fn setup_and_work_unwinds_drop_only_after_real_native_join() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    for setup in [false, true] {
        let (bound, r) = local();
        let mut witness = None;
        let failed = catch_unwind(AssertUnwindSafe(|| {
            let _owned = bound
                .start(r.clone(), |owned| {
                    witness = Some(owned.joined.clone());
                    if setup {
                        panic!("controlled setup failure after native acquisition");
                    }
                })
                .unwrap();
            panic!("controlled work failure after fixture setup");
        }));
        assert!(failed.is_err());
        assert!(witness.unwrap().load(Ordering::Acquire));
        assert!(r.present(Phase::ServerExit));
    }
}

#[test]
fn server_only_protocol_control_returns_the_original_429_headers_and_body() {
    let (bound, r) = local();
    let address = bound.address;
    let mut server = bound.start(r.clone(), |_| {}).unwrap();
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream
        .write_all(b"GET /sample HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let result = server.finish();
    assert!(server.joined.load(Ordering::Acquire));
    assert_eq!(result, Ok(()));
    assert_eq!(response, RESPONSE);
    assert!(r.present(Phase::ServerHeaders) && r.present(Phase::ServerReply));
    assert!(!r.present(Phase::RequestBegin));
}

#[test]
fn oversized_header_is_rejected_at_the_fixed_cap_and_the_thread_is_joined() {
    let (bound, r) = local();
    let address = bound.address;
    let mut server = bound.start(r.clone(), |_| {}).unwrap();
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream.write_all(&[b'X'; 8192]).unwrap();
    let until = Instant::now() + Duration::from_secs(2);
    while !r.present(Phase::ServerExit) {
        assert!(Instant::now() < until);
        thread::yield_now();
    }
    let result = server.finish();
    assert!(server.joined.load(Ordering::Acquire));
    assert_eq!(result, Err(Failure::HeaderTooLarge));
    assert!(!r.present(Phase::ServerHeaders) && !r.present(Phase::ServerReply));
}
