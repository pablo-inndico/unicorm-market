//! A worker that can no longer deliver must say so: the consumer sees an
//! explicit health state and `poll` fails instead of reporting "no events"
//! forever.
use std::{
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

use crate::{AdapterConfig, AdapterHealth, BinancePublicAdapter};

fn closed_endpoint() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("local port");
    let port = listener.local_addr().expect("local address").port();
    drop(listener);
    format!("127.0.0.1:{port}")
}

fn unreachable_config(reconnect_limit: u32) -> AdapterConfig {
    let mut config = AdapterConfig::btcusdt();
    let address = closed_endpoint();
    config.endpoint = format!("ws://{address}/stream");
    config.snapshot_endpoint = format!("http://{address}/depth");
    config.exchange_info_endpoint = format!("http://{address}/exchangeInfo");
    config.reconnect_limit = reconnect_limit;
    config.reconnect_backoff = Duration::from_millis(20);
    config.transport_timeout = Duration::from_millis(200);
    config
}

fn poll_until<F>(adapter: &mut BinancePublicAdapter, mut done: F) -> Result<(), String>
where
    F: FnMut(&BinancePublicAdapter) -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        adapter.poll()?;
        if done(adapter) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

#[test]
fn a_worker_that_exhausted_its_retries_fails_the_poll_with_the_reason() {
    let mut adapter = BinancePublicAdapter::start(unreachable_config(0)).unwrap();

    let error =
        poll_until(&mut adapter, |_| false).expect_err("a dead worker kept answering `no events`");

    assert!(error.contains("reconnect budget exhausted"), "{error}");
    assert!(error.contains("snapshot"), "the cause is missing: {error}");
    match adapter.health() {
        AdapterHealth::Dead { reason } => assert_eq!(reason, error),
        other => panic!("expected a dead worker, got {other:?}"),
    }
    assert!(adapter.poll().is_err(), "death must be permanent");
}

#[test]
fn a_worker_between_attempts_reports_recovering_with_its_cause() {
    let mut adapter = BinancePublicAdapter::start(unreachable_config(1_000)).unwrap();

    poll_until(&mut adapter, |adapter| {
        matches!(adapter.health(), AdapterHealth::Recovering { .. })
    })
    .expect("a recovering worker is not dead");

    match adapter.health() {
        AdapterHealth::Recovering {
            cause, attempts, ..
        } => {
            assert_eq!(cause, "snapshot");
            assert!(attempts >= 1);
        }
        other => panic!("expected a recovering worker, got {other:?}"),
    }
    adapter.stop();
}

#[test]
fn a_worker_stopped_by_its_owner_is_stopped_not_dead() {
    let mut adapter = BinancePublicAdapter::start(unreachable_config(1_000)).unwrap();
    assert_eq!(adapter.health(), AdapterHealth::Connecting);

    adapter.stop();

    assert_eq!(adapter.health(), AdapterHealth::Stopped);
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        assert_eq!(adapter.poll(), Ok(None), "an owner stop is not a failure");
        thread::sleep(Duration::from_millis(20));
    }
}
