//! Name resolution is part of the establishment bound.
//!
//! `ToSocketAddrs` calls the system resolver, which has no timeout of its own.
//! A stalled resolver must fail the attempt as a transport loss within the
//! same bound as the TCP connect, so recovery can publish a newer generation.
use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
    thread,
    time::{Duration, Instant},
};

use super::resolve_within;

#[test]
fn a_stalled_resolver_fails_within_the_bound_as_a_transport_loss() {
    let started = Instant::now();
    let failure = resolve_within(Duration::from_millis(50), || {
        thread::sleep(Duration::from_secs(5));
        Ok(Vec::new())
    })
    .expect_err("a resolver slower than the bound must fail the attempt");
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(failure.code(), 1, "a stalled resolver is a transport loss");
    assert!(
        failure
            .to_string()
            .contains("DNS resolution exceeded 50 ms")
    );
}

#[test]
fn resolved_addresses_pass_through_unchanged() {
    let expected = vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 443))];
    let copy = expected.clone();
    let resolved = resolve_within(Duration::from_secs(1), move || Ok(copy)).unwrap();
    assert_eq!(resolved, expected);
}

#[test]
fn a_resolver_error_keeps_its_detail() {
    let failure = resolve_within(Duration::from_secs(1), || {
        Err(io::Error::other("no such host"))
    })
    .expect_err("a resolver error must fail the attempt");
    assert_eq!(failure.code(), 1);
    assert!(failure.to_string().contains("no such host"));
}
