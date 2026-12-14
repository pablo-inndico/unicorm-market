//! A silent resolver must not stop a route that can still reach its last address.
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener},
    thread,
    time::{Duration, Instant},
};

use super::super::{connect_remembering, get_json_remembering};
use super::AddressMemory;

const BOUND: Duration = Duration::from_millis(50);

fn address(last: u8) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::new(192, 0, 2, last), 443))
}

fn dead() -> io::Result<Vec<SocketAddr>> {
    Err(io::Error::other("no such host"))
}

#[test]
fn a_failed_lookup_reuses_the_last_answer() {
    let memory = AddressMemory::default();
    let first = memory.lookup("fstream.example", 443, BOUND, || Ok(vec![address(1)]));
    assert_eq!(first.unwrap(), vec![address(1)]);
    assert_eq!(memory.reuses(), 0);
    let second = memory.lookup("fstream.example", 443, BOUND, dead);
    assert_eq!(second.unwrap(), vec![address(1)]);
    assert_eq!(memory.reuses(), 1);
}

#[test]
fn a_stalled_lookup_reuses_the_last_answer_within_the_bound() {
    let memory = AddressMemory::default();
    memory
        .lookup("fstream.example", 443, BOUND, || Ok(vec![address(1)]))
        .unwrap();
    let started = Instant::now();
    let stalled = memory.lookup("fstream.example", 443, BOUND, || {
        thread::sleep(Duration::from_secs(5));
        Ok(vec![address(9)])
    });
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(stalled.unwrap(), vec![address(1)]);
}

#[test]
fn a_remembered_endpoint_waits_only_a_short_grace_for_a_stalled_lookup() {
    let memory = AddressMemory::default();
    memory
        .lookup("fstream.example", 443, BOUND, || Ok(vec![address(1)]))
        .unwrap();
    let started = Instant::now();
    let stalled = memory.lookup("fstream.example", 443, Duration::from_secs(5), || {
        thread::sleep(Duration::from_secs(10));
        Ok(vec![address(9)])
    });
    assert_eq!(stalled.unwrap(), vec![address(1)]);
    assert!(
        started.elapsed() < Duration::from_millis(2500),
        "a remembered endpoint must not spend the whole establishment bound on DNS"
    );
}

#[test]
fn an_empty_answer_reuses_the_last_answer() {
    let memory = AddressMemory::default();
    memory
        .lookup("fstream.example", 443, BOUND, || Ok(vec![address(1)]))
        .unwrap();
    let empty = memory.lookup("fstream.example", 443, BOUND, || Ok(Vec::new()));
    assert_eq!(empty.unwrap(), vec![address(1)]);
}

#[test]
fn an_endpoint_that_never_resolved_keeps_the_lookup_failure() {
    let memory = AddressMemory::default();
    let failure = memory
        .lookup("fstream.example", 443, BOUND, dead)
        .expect_err("nothing is remembered for this endpoint");
    assert_eq!(failure.code(), 1);
    assert!(failure.to_string().contains("no such host"));
    let stalled = memory
        .lookup("fstream.example", 443, BOUND, || {
            thread::sleep(Duration::from_secs(5));
            Ok(Vec::new())
        })
        .expect_err("a stalled first lookup still fails the attempt");
    assert!(
        stalled
            .to_string()
            .contains("DNS resolution exceeded 50 ms")
    );
    assert_eq!(memory.reuses(), 0);
}

#[test]
fn a_fresh_answer_replaces_the_remembered_one() {
    let memory = AddressMemory::default();
    memory
        .lookup("fstream.example", 443, BOUND, || Ok(vec![address(1)]))
        .unwrap();
    memory
        .lookup("fstream.example", 443, BOUND, || Ok(vec![address(2)]))
        .unwrap();
    let reused = memory.lookup("FSTREAM.example", 443, BOUND, dead);
    assert_eq!(
        reused.unwrap(),
        vec![address(2)],
        "host names are case-blind"
    );
}

#[test]
fn answers_are_remembered_per_host_and_port() {
    let memory = AddressMemory::default();
    memory
        .lookup("fstream.example", 443, BOUND, || Ok(vec![address(1)]))
        .unwrap();
    assert!(memory.lookup("fapi.example", 443, BOUND, dead).is_err());
    assert!(memory.lookup("fstream.example", 9443, BOUND, dead).is_err());
}

/// A local peer reached through a name that no resolver knows.
fn remembered_peer(memory: &AddressMemory, host: &str) -> (TcpListener, u16) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let local = listener.local_addr().unwrap();
    memory
        .lookup(host, local.port(), BOUND, move || Ok(vec![local]))
        .unwrap();
    (listener, local.port())
}

#[test]
fn a_stream_reconnects_to_its_last_address_while_dns_is_silent() {
    let memory = AddressMemory::default();
    let (listener, port) = remembered_peer(&memory, "stream.address-memory.invalid");
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut socket = tungstenite::accept(stream).unwrap();
        socket.send(tungstenite::Message::text("hello")).unwrap();
    });
    let endpoint = format!("ws://stream.address-memory.invalid:{port}/ws");
    let mut socket = connect_remembering(&memory, &endpoint, Duration::from_secs(2))
        .expect("the remembered address must carry the reconnection");
    assert_eq!(socket.read().unwrap().into_text().unwrap(), "hello");
    assert_eq!(memory.reuses(), 1);
    server.join().unwrap();
}

#[test]
fn a_rest_request_reaches_its_last_address_while_dns_is_silent() {
    let memory = AddressMemory::default();
    let (listener, port) = remembered_peer(&memory, "rest.address-memory.invalid");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0_u8; 1024];
        let read = stream.read(&mut request).unwrap();
        let body = r#"{"ok":true}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
        String::from_utf8_lossy(&request[..read]).into_owned()
    });
    let endpoint = format!("http://rest.address-memory.invalid:{port}/fapi/v1/depth");
    let query = [("symbol", "BTCUSDT".to_owned())];
    let payload = get_json_remembering(&memory, Duration::from_secs(2), &endpoint, &query)
        .expect("the remembered address must carry the request");
    assert_eq!(payload["ok"], true);
    let request = server.join().unwrap();
    assert!(request.starts_with("GET /fapi/v1/depth?symbol=BTCUSDT "));
    assert!(
        request
            .to_ascii_lowercase()
            .contains("host: rest.address-memory.invalid"),
        "the request keeps the host name: {request}"
    );
    assert_eq!(memory.reuses(), 1);
}

#[test]
fn a_rest_request_to_an_unknown_name_fails_within_its_bound() {
    let memory = AddressMemory::default();
    let started = Instant::now();
    let failure = get_json_remembering(
        &memory,
        Duration::from_millis(300),
        "http://never-seen.address-memory.invalid:8080/x",
        &[],
    )
    .expect_err("an unknown name with nothing remembered must fail");
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(failure.contains("DNS"), "the failure names DNS: {failure}");
}
