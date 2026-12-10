//! Socket-scoped synthetic key; owned bounded server with actual unwind cleanup.
use super::*;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
const CANARY: &str = "synthetic-top-position-source-wire-canary";
pub(super) struct Server {
    pub(super) endpoint: String,
    address: SocketAddr,
    headers: mpsc::Receiver<String>,
    stop: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    connections: Arc<AtomicUsize>,
    join: Option<JoinHandle<()>>,
}
impl Server {
    pub(super) fn new(status: u16, body: &str, hold: bool) -> Self {
        assert!(body.len() <= 1024 * 1024 + 1);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(!hold));
        let closed = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(AtomicUsize::new(0));
        let (sender, headers) = mpsc::sync_channel(1);
        let (stopped, released, disconnected, count) = (
            stop.clone(),
            release.clone(),
            closed.clone(),
            connections.clone(),
        );
        let response = format!(
            "HTTP/1.1 {status} fixture\r\nContent-Length: {}\r\nRetry-After: 60\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let join = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !stopped.load(Ordering::Acquire) && Instant::now() < deadline {
                let Ok((mut socket, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                };
                count.fetch_add(1, Ordering::AcqRel);
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_millis(25)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_millis(100)))
                    .unwrap();
                let mut bytes = Vec::with_capacity(1024);
                let mut byte = [0];
                while !stopped.load(Ordering::Acquire)
                    && Instant::now() < deadline
                    && bytes.len() < 16384
                {
                    match socket.read(&mut byte) {
                        Ok(0) => return,
                        Ok(_) => {
                            bytes.push(byte[0]);
                            if bytes.ends_with(b"\r\n\r\n") {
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
                if !bytes.ends_with(b"\r\n\r\n") {
                    return;
                }
                let Ok(header) = String::from_utf8(bytes) else {
                    return;
                };
                if sender.try_send(header).is_err() {
                    return;
                }
                while !released.load(Ordering::Acquire)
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
                if released.load(Ordering::Acquire) && !stopped.load(Ordering::Acquire) {
                    let _ = socket.write_all(response.as_bytes());
                }
                return;
            }
        });
        Self {
            endpoint: format!(
                "http://{address}{}",
                crate::positioning::TOP_TRADER_POSITION_ROUTE
            ),
            address,
            headers,
            stop,
            release,
            closed,
            connections,
            join: Some(join),
        }
    }
    pub(super) fn credential(&self) -> MarketDataCredential {
        MarketDataCredential::for_loopback_test(CANARY, 11, self.address).unwrap()
    }
    pub(super) fn request(&self) -> String {
        self.headers.recv_timeout(Duration::from_secs(5)).unwrap()
    }
    pub(super) fn release(&self) {
        self.release.store(true, Ordering::Release);
    }
    pub(super) fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    pub(super) fn finish(mut self) -> usize {
        self.stop_and_join()
            .expect("owned top-position fixture join");
        self.connections.load(Ordering::Acquire)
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
                eprintln!("top-position fixture cleanup failed during unwind");
            } else {
                panic!("owned top-position fixture cleanup failed");
            }
        }
    }
}
pub(super) fn header_has_key(header: &str) -> bool {
    let values = header
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("x-mbx-apikey"))
        .map(|(_, value)| value.trim())
        .collect::<Vec<_>>();
    values == [CANARY]
}
