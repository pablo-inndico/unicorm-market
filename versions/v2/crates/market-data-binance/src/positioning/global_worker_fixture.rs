use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(super) struct Server {
    pub(super) endpoint: String,
    request: mpsc::Receiver<String>,
    stop: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Server {
    pub(super) fn new(status: u16, body: &str, hold: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(!hold));
        let closed = Arc::new(AtomicBool::new(false));
        let (send, request) = mpsc::sync_channel(1);
        let (stopped, released, disconnected) = (stop.clone(), release.clone(), closed.clone());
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
                if socket
                    .set_read_timeout(Some(Duration::from_millis(25)))
                    .is_err()
                    || socket
                        .set_write_timeout(Some(Duration::from_millis(100)))
                        .is_err()
                {
                    return;
                }
                let mut header = Vec::new();
                let mut byte = [0_u8];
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
                        Err(error)
                            if matches!(
                                error.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) => {}
                        Err(_) => return,
                    }
                }
                let _ = send.try_send(String::from_utf8_lossy(&header).into_owned());
                while !released.load(Ordering::Acquire)
                    && !stopped.load(Ordering::Acquire)
                    && Instant::now() < deadline
                {
                    match socket.read(&mut byte) {
                        Ok(0) => {
                            disconnected.store(true, Ordering::Release);
                            return;
                        }
                        Err(error)
                            if matches!(
                                error.kind(),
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
            endpoint: format!("http://{address}/futures/data/globalLongShortAccountRatio"),
            request,
            stop,
            release,
            closed,
            join: Some(join),
        }
    }

    pub(super) fn request(&self) -> String {
        self.request.recv_timeout(Duration::from_secs(5)).unwrap()
    }
    pub(super) fn release(&self) {
        self.release.store(true, Ordering::Release);
    }
    pub(super) fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    pub(super) fn finish(mut self) {
        assert!(self.stop_and_join().is_ok(), "fixture worker panicked");
    }

    fn stop_and_join(&mut self) -> thread::Result<()> {
        self.stop.store(true, Ordering::Release);
        self.join.take().map_or(Ok(()), JoinHandle::join)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}
