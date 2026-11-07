//! Owned bounded loopback server; captured canaries remain test-memory only.
use crate::sampled_worker::{credential::Credential, transport::SampledHttpRequest};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
pub(super) const CANARY: &str = "synthetic-f2-wire-canary-never-a-real-key";
pub(super) struct Server {
    pub(super) endpoint: String,
    address: SocketAddr,
    request: mpsc::Receiver<String>,
    stop: Arc<AtomicBool>,
    seen: Arc<AtomicBool>,
    released: Arc<AtomicBool>,
    headers_sent: Arc<AtomicBool>,
    connections: Arc<AtomicUsize>,
    closed: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}
impl Server {
    pub(super) fn new(status: u16, body: &str, extra_headers: &str, hold: bool) -> Self {
        assert!(body.len() <= 1024 * 1024 + 1);
        let response = format!(
            "HTTP/1.1 {status} fixture\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{body}",
            body.len()
        );
        Self::start(response, hold, Duration::ZERO, Duration::ZERO)
    }
    pub(super) fn chunked(body: &str) -> Self {
        assert!(body.len() <= 1024 * 1024 + 1);
        let response = format!(
            "HTTP/1.1 200 fixture\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
            body.len()
        );
        Self::start(response, false, Duration::ZERO, Duration::ZERO)
    }
    pub(super) fn delayed() -> Self {
        Self::start(
            "HTTP/1.1 200 fixture\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]".into(),
            false,
            Duration::from_millis(1200),
            Duration::from_millis(1200),
        )
    }
    fn start(response: String, hold: bool, head_delay: Duration, body_delay: Duration) -> Self {
        assert!(response.len() <= 2 * 1024 * 1024);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(AtomicBool::new(false));
        let released = Arc::new(AtomicBool::new(!hold));
        let headers_sent = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(AtomicUsize::new(0));
        let (send, request) = mpsc::sync_channel(1);
        let (stopped, observed, disconnected) = (stop.clone(), seen.clone(), closed.clone());
        let (release, sent) = (released.clone(), headers_sent.clone());
        let connected = connections.clone();
        let join = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !stopped.load(Ordering::Acquire) && Instant::now() < deadline {
                let Ok((mut socket, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                };
                connected.fetch_add(1, Ordering::AcqRel);
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_millis(25)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_millis(100)))
                    .unwrap();
                let mut header = Vec::with_capacity(1024);
                let mut byte = [0];
                while !stopped.load(Ordering::Acquire)
                    && Instant::now() < deadline
                    && header.len() < 16384
                {
                    match socket.read(&mut byte) {
                        Ok(0) => return,
                        Ok(_) => {
                            header.push(byte[0]);
                            if header.ends_with(b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) => {}
                        Err(_) => return,
                    }
                }
                if !header.ends_with(b"\r\n\r\n") {
                    return;
                }
                let Ok(header) = String::from_utf8(header) else {
                    return;
                };
                if send.try_send(header).is_err() {
                    return;
                }
                observed.store(true, Ordering::Release);
                while !release.load(Ordering::Acquire)
                    && !stopped.load(Ordering::Acquire)
                    && Instant::now() < deadline
                {
                    match socket.read(&mut byte) {
                        Ok(0) => {
                            disconnected.store(true, Ordering::Release);
                            return;
                        }
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) => {}
                        Err(_) => return,
                        Ok(_) => {}
                    }
                }
                if !release.load(Ordering::Acquire) || !pause(head_delay, &stopped) {
                    return;
                }
                let boundary = response.find("\r\n\r\n").unwrap() + 4;
                if socket.write_all(&response.as_bytes()[..boundary]).is_err() {
                    return;
                }
                sent.store(true, Ordering::Release);
                if pause(body_delay, &stopped) {
                    let _ = socket.write_all(&response.as_bytes()[boundary..]);
                }
                return;
            }
        });
        Self {
            endpoint: format!(
                "http://{address}/futures/data/topLongShortAccountRatio?symbol=BTCUSDT&period=5m&limit=1"
            ),
            address,
            request,
            stop,
            seen,
            released,
            headers_sent,
            connections,
            closed,
            join: Some(join),
        }
    }
    pub(super) fn credential(&self, generation: u64) -> Credential {
        Credential::for_loopback_test(CANARY, generation, self.address).unwrap()
    }
    pub(super) fn input(&self) -> SampledHttpRequest {
        SampledHttpRequest {
            url: self.endpoint.clone(),
            source_revision: 7,
            source_fingerprint: 19,
            sampler_generation: 3,
            request_sequence: 1,
            provider_weight: 0,
        }
    }
    pub(super) fn release(&self) {
        self.released.store(true, Ordering::Release);
    }
    pub(super) fn headers_sent(&self) -> bool {
        self.headers_sent.load(Ordering::Acquire)
    }
    pub(super) fn seen(&self) -> bool {
        self.seen.load(Ordering::Acquire)
    }
    pub(super) fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    pub(super) fn finish(self) -> Option<String> {
        self.finish_with_count().0
    }
    pub(super) fn finish_with_count(mut self) -> (Option<String>, usize) {
        self.stop_and_join()
            .expect("owned auth fixture join must succeed");
        (
            self.request.try_recv().ok(),
            self.connections.load(Ordering::Acquire),
        )
    }
    fn stop_and_join(&mut self) -> thread::Result<()> {
        self.stop.store(true, Ordering::Release);
        self.join.take().map_or(Ok(()), JoinHandle::join)
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if self.stop_and_join().is_err() {
            if thread::panicking() {
                eprintln!("owned auth fixture cleanup failed during unwind");
            } else {
                panic!("owned auth fixture cleanup failed");
            }
        }
    }
}
pub(super) fn header_has_key(request: &str) -> bool {
    let values = request
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("x-mbx-apikey"))
        .map(|(_, value)| value.trim())
        .collect::<Vec<_>>();
    values == [CANARY]
}
pub(super) fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let result = runtime.block_on(future);
    drop(runtime);
    result
}

fn pause(delay: Duration, stop: &AtomicBool) -> bool {
    let deadline = Instant::now() + delay;
    while Instant::now() < deadline && !stop.load(Ordering::Acquire) {
        thread::sleep(Duration::from_millis(1));
    }
    !stop.load(Ordering::Acquire)
}
