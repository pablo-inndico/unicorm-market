//! Thread-scoped observations of the actual resolver route, never a fake DNS result.
use super::*;
use std::cell::Cell;

thread_local! {
    static ENTRIES: Cell<Option<usize>> = const { Cell::new(None) };
}
pub(super) fn constructor_entered() {
    ENTRIES.with(|v| {
        if let Some(n) = v.get() {
            v.set(Some(n.saturating_add(1)));
        }
    });
}
struct Observation(Option<usize>);
impl Observation {
    fn begin() -> Self {
        let old = ENTRIES.with(Cell::get);
        assert_eq!(old, None, "one observation per test thread");
        let owned = Self(old);
        ENTRIES.with(|v| v.set(Some(0)));
        owned
    }
    fn count(&self) -> usize {
        ENTRIES.with(Cell::get).unwrap()
    }
}
impl Drop for Observation {
    fn drop(&mut self) {
        ENTRIES.with(|v| v.set(self.0));
    }
}

#[test]
fn actual_numeric_route_preserves_address_port_generation_without_a_constructor() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let observed = Observation::begin();
    for (host, expected) in [
        ("127.0.0.1", "127.0.0.1"),
        ("127.0.0.1...", "127.0.0.1"),
        ("::1", "::1"),
        ("2001:db8::1.", "2001:db8::1"),
        ("::ffff:192.0.2.1", "::ffff:192.0.2.1"),
    ] {
        for port in [0, 443, u16::MAX] {
            for generation in [0, 1, u64::MAX] {
                let address = runtime
                    .block_on(resolve_one(host, port, generation))
                    .unwrap();
                assert_eq!(address, SocketAddr::new(expected.parse().unwrap(), port));
                assert_eq!(observed.count(), 0, "numeric route constructed a resolver");
            }
        }
    }
}

#[test]
fn rejected_literal_forms_are_not_silently_normalized() {
    for host in [
        "[::1]",
        "fe80::1%en0",
        " 127.0.0.1",
        "127.0.0.1 ",
        "127.000.0.1",
        "127.1",
        "2130706433",
        "0x7f000001",
        "binance.com",
        "",
    ] {
        assert_eq!(numeric_address(host, 443), None, "nonliteral {host:?}");
    }
}

#[test]
fn constructor_witness_is_opt_in_and_restored_on_unwind() {
    assert_eq!(ENTRIES.with(Cell::get), None);
    constructor_entered();
    assert_eq!(ENTRIES.with(Cell::get), None);
    let result = std::panic::catch_unwind(|| {
        let observed = Observation::begin();
        constructor_entered();
        assert_eq!(observed.count(), 1);
        panic!("controlled observer unwind");
    });
    assert!(result.is_err());
    assert_eq!(ENTRIES.with(Cell::get), None);
}

#[test]
fn generation_address_selection_keeps_the_existing_deduplicated_order() {
    let a: SocketAddr = "127.0.0.1:443".parse().unwrap();
    let b: SocketAddr = "[::1]:443".parse().unwrap();
    let input = [b, a, a];
    for (generation, expected) in [(0, a), (1, b), (2, a), (u64::MAX, b)] {
        assert_eq!(
            select_generation_address(&input, generation),
            Some(expected)
        );
    }
    assert_eq!(select_generation_address(&[], 0), None);
}
