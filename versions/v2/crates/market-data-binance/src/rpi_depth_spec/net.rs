use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crate::rpi_depth::RpiTransportPolicy;

pub(super) fn transport_policy() -> RpiTransportPolicy {
    RpiTransportPolicy {
        connect_timeout: Duration::from_millis(50),
        establishment_timeout: Duration::from_millis(150),
        request_timeout: Duration::from_millis(150),
        established_read_timeout: Duration::from_millis(50),
        max_response_bytes: 64,
    }
}

pub(super) fn spawn_server(
    handler: impl FnOnce(TcpStream) + Send + 'static,
) -> (SocketAddr, Arc<AtomicU64>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let address = listener.local_addr().expect("address");
    let accepts = Arc::new(AtomicU64::new(0));
    let worker_accepts = Arc::clone(&accepts);
    let worker = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    worker_accepts.fetch_add(1, Ordering::Relaxed);
                    handler(stream);
                    return;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return;
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                Err(error) => panic!("accept: {error}"),
            }
        }
    });
    (address, accepts, worker)
}

pub(super) fn spawn_same_host_redirect() -> (SocketAddr, Arc<AtomicU64>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let address = listener.local_addr().expect("address");
    let accepts = Arc::new(AtomicU64::new(0));
    let worker_accepts = Arc::clone(&accepts);
    let worker = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let count = worker_accepts.fetch_add(1, Ordering::Relaxed) + 1;
                    drain_request(&stream);
                    if count == 1 {
                        write!(
                            stream,
                            "HTTP/1.1 302 Found\r\nLocation: http://rpi.test:{}/second\r\nContent-Length: 0\r\n\r\n",
                            address.port()
                        )
                        .expect("redirect");
                    } else {
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
                        return;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(error) => panic!("accept: {error}"),
            }
        }
    });
    (address, accepts, worker)
}

pub(super) fn drain_request(mut stream: &TcpStream) {
    stream
        .set_read_timeout(Some(Duration::from_millis(50)))
        .expect("read timeout");
    let mut bytes = [0_u8; 2_048];
    let _ = stream.read(&mut bytes);
}
