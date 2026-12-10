use crate::{AdapterConfig, OpenInterestConfig};

const CARGO_MANIFEST: &str = include_str!("../Cargo.toml");
const FUTURES_WORKER: &str = include_str!("futures_transport.rs");
const OPEN_INTEREST_WORKER: &str = include_str!("open_interest.rs");

#[test]
fn normal_snapshot_grid_and_current_oi_keep_frozen_request_and_resolver_contract() {
    let futures = AdapterConfig::btcusdt();
    assert_eq!(
        futures.snapshot_endpoint,
        "https://fapi.binance.com/fapi/v1/depth"
    );
    assert_eq!(
        futures.exchange_info_endpoint,
        "https://fapi.binance.com/fapi/v1/exchangeInfo"
    );
    let current_oi = OpenInterestConfig::btcusdt();
    assert_eq!(
        current_oi.endpoint,
        "https://fapi.binance.com/fapi/v1/openInterest"
    );

    let reqwest_dependency = CARGO_MANIFEST
        .lines()
        .find(|line| line.starts_with("reqwest = "))
        .expect("reqwest dependency");
    assert_eq!(
        reqwest_dependency,
        r#"reqwest = { version = "0.12", default-features = false, features = ["blocking", "json", "rustls-tls"] }"#
    );
    assert!(!reqwest_dependency.contains("hickory-dns"));

    // Revised 2026-12-08: grid and snapshot share one default-resolver client
    // whose only change is the explicit establishment/request bound.
    // Revised 2026-12-10: the name is still resolved by the system resolver
    // (`to_socket_addrs`), now inside the same bound, and the request is
    // pinned to that answer. Only when the lookup fails does the client reuse
    // the last answer the system resolver gave for the same host and port.
    assert_eq!(FUTURES_WORKER.matches("Client::builder()").count(), 1);
    assert!(
        FUTURES_WORKER
            .contains("get_json_remembering(memory, config.transport_timeout, endpoint, query)")
    );
    assert!(FUTURES_WORKER.contains("Client::builder().connect_timeout(timeout).timeout(timeout)"));
    assert!(FUTURES_WORKER.contains("get_json(config, &config.snapshot_endpoint, &query)"));
    assert!(FUTURES_WORKER.contains("(\"limit\", \"1000\".to_owned())"));
    assert!(FUTURES_WORKER.contains("get_json(config, &config.exchange_info_endpoint, &[])"));
    assert!(!FUTURES_WORKER.contains("hickory"));
    assert!(!FUTURES_WORKER.contains(".resolve("));
    assert_eq!(FUTURES_WORKER.matches("to_socket_addrs()").count(), 2);
    assert_eq!(
        FUTURES_WORKER
            .matches(".resolve_to_addrs(host, &addresses)")
            .count(),
        1,
        "the request may only be pinned to the system resolver's own answer"
    );

    assert_eq!(
        OPEN_INTEREST_WORKER
            .matches("reqwest::blocking::Client::new()")
            .count(),
        1,
        "current OI must retain its default client"
    );
    assert!(OPEN_INTEREST_WORKER.contains(".get(&config.endpoint)"));
    assert!(OPEN_INTEREST_WORKER.contains(".query(&[(\"symbol\", &config.symbol)])"));
    assert!(!OPEN_INTEREST_WORKER.contains("hickory"));
    assert!(!OPEN_INTEREST_WORKER.contains(".resolve("));
}
