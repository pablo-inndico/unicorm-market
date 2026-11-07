use std::{
    io::Read,
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(super) struct Server {
    pub(super) url: String,
    pub(super) accepted: Arc<AtomicBool>,
    pub(super) peer_closed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}
impl Server {
    pub(super) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/history", listener.local_addr().unwrap());
        let accepted = Arc::new(AtomicBool::new(false));
        let peer_closed = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (ready, closed, stopped) = (accepted.clone(), peer_closed.clone(), stop.clone());
        let join = thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                };
                stream
                    .set_read_timeout(Some(Duration::from_millis(50)))
                    .unwrap();
                let deadline = Instant::now() + Duration::from_secs(2);
                let mut header = Vec::new();
                let mut byte = [0];
                while !header.ends_with(b"\r\n\r\n")
                    && header.len() < 16_384
                    && Instant::now() < deadline
                    && !stopped.load(Ordering::Acquire)
                {
                    match stream.read(&mut byte) {
                        Ok(1) => header.push(byte[0]),
                        Ok(0) => return,
                        Err(error)
                            if matches!(
                                error.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) => {}
                        _ => return,
                    }
                }
                if !header.ends_with(b"\r\n\r\n") {
                    return;
                }
                ready.store(true, Ordering::Release);
                while !stopped.load(Ordering::Acquire) {
                    match stream.read(&mut byte) {
                        Ok(0) => {
                            closed.store(true, Ordering::Release);
                            return;
                        }
                        Err(error)
                            if matches!(
                                error.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) => {}
                        Ok(_) => {}
                        Err(_) => return,
                    }
                }
                return;
            }
        });
        Self {
            url,
            accepted,
            peer_closed,
            stop,
            join: Some(join),
        }
    }
    pub(super) fn close(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            join.join().expect("actual timeout server join");
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.close();
    }
}
