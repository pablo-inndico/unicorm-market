//! Owned local test server and public fixture material; no provider credentials.
use super::*;
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};
use std::{
    io::Write,
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tungstenite::{
    HandshakeError, client_tls_with_config, error::TlsError, stream::MaybeTlsStream,
};

pub(super) const CA: &[u8] = include_bytes!("../../../../fixtures/rpi-test-ca.der");
const CERTIFICATE: &[u8] = include_bytes!("../../../../fixtures/rpi-test-server.der");
const KEY: &[u8] = include_bytes!("../../../../fixtures/rpi-test-key.der");
pub(super) type ClientFailure =
    HandshakeError<tungstenite::handshake::client::ClientHandshake<MaybeTlsStream<TcpStream>>>;

pub(super) fn trusted_config() -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(CA.to_vec())).unwrap();
    Arc::new(build_config(roots).unwrap())
}
pub(super) fn client(
    connector: Option<Connector>,
    host: &str,
    address: SocketAddr,
) -> Result<super::super::connect::RpiWebSocket, Box<ClientFailure>> {
    let socket = TcpStream::connect_timeout(&address, Duration::from_secs(1)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    client_tls_with_config(
        format!("wss://{host}:{}/ws", address.port()),
        socket,
        Some(super::super::connect::rpi_websocket_config()),
        connector,
    )
    .map(|(socket, _)| socket)
    .map_err(Box::new)
}
pub(super) fn certificate_error(error: &ClientFailure) -> Option<&rustls::CertificateError> {
    let error = match error {
        HandshakeError::Failure(tungstenite::Error::Tls(TlsError::Rustls(error))) => error,
        HandshakeError::Failure(tungstenite::Error::Io(error)) => {
            error.get_ref()?.downcast_ref::<rustls::Error>()?
        }
        _ => return None,
    };
    match error {
        rustls::Error::InvalidCertificate(certificate) => Some(certificate),
        _ => None,
    }
}

pub(super) struct Server {
    pub(super) address: SocketAddr,
    stop: Arc<AtomicBool>,
    socket: Arc<Mutex<Option<TcpStream>>>,
    join: Option<JoinHandle<()>>,
}
impl Server {
    pub(super) fn start(incomplete_record: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let socket = Arc::new(Mutex::new(None));
        let worker_stop = stop.clone();
        let worker_socket = socket.clone();
        let join = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline && !worker_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        stream
                            .set_read_timeout(Some(Duration::from_secs(5)))
                            .unwrap();
                        stream
                            .set_write_timeout(Some(Duration::from_secs(1)))
                            .unwrap();
                        *worker_socket.lock().unwrap() = Some(stream.try_clone().unwrap());
                        if incomplete_record {
                            // Valid TLS handshake record header advertising256 payload bytes.
                            if stream.write_all(&[0x16, 0x03, 0x03, 0x01, 0x00]).is_ok() {
                                for _ in 0..250 {
                                    if worker_stop.load(Ordering::Acquire)
                                        || stream.write_all(&[0]).is_err()
                                    {
                                        break;
                                    }
                                    let _ = stream.flush();
                                    thread::sleep(Duration::from_millis(10));
                                }
                            }
                        } else {
                            let config = ServerConfig::builder_with_provider(Arc::new(
                                rustls::crypto::ring::default_provider(),
                            ))
                            .with_safe_default_protocol_versions()
                            .unwrap()
                            .with_no_client_auth()
                            .with_single_cert(
                                vec![CertificateDer::from(CERTIFICATE.to_vec())],
                                PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
                            )
                            .unwrap();
                            let connection = ServerConnection::new(Arc::new(config)).unwrap();
                            let stream = StreamOwned::new(connection, stream);
                            if let Ok(mut websocket) = tungstenite::accept(stream) {
                                let _ = websocket.close(None);
                            }
                        }
                        return;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1))
                    }
                    Err(error) => panic!("test TLS accept failed: {error}"),
                }
            }
        });
        Self {
            address,
            stop,
            socket,
            join: Some(join),
        }
    }
    pub(super) fn finish(mut self) {
        self.close_socket();
        self.join
            .take()
            .unwrap()
            .join()
            .expect("actual test TLS server join");
    }
    fn close_socket(&self) {
        self.stop.store(true, Ordering::Release);
        if let Ok(socket) = self.socket.lock()
            && let Some(socket) = socket.as_ref()
        {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.close_socket();
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}
