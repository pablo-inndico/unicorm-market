//! Structural characterization of the existing currency control API.
use super::TradeCurrency;
use std::cell::Cell;

#[test]
fn callback_runs_once_when_busy_and_when_a_writer_completes_during_read() {
    eprintln!(
        "trade_currency_bytes={} writer_stack_bytes={}",
        std::mem::size_of::<TradeCurrency>(),
        std::mem::size_of::<super::CurrencyWrite<'_>>()
    );
    let currency = TradeCurrency::default();
    let reads = Cell::new(0);
    let writer = currency.begin();
    let (snapshot, value) = currency.snapshot_with(|| {
        reads.set(reads.get() + 1);
        17
    });
    assert!(snapshot.is_none());
    assert_eq!((reads.get(), value), (1, 17));
    drop(writer);
    let (snapshot, value) = currency.snapshot_with(|| {
        reads.set(reads.get() + 1);
        let writer = currency.begin();
        drop(writer);
        23
    });
    assert!(snapshot.is_none(), "completed writer changes the revision");
    assert_eq!((reads.get(), value), (2, 23));
    assert!(currency.snapshot().is_some());
}

#[test]
fn independent_currency_instances_do_not_share_writer_pressure() {
    let first = TradeCurrency::default();
    let second = TradeCurrency::default();
    let writer = first.begin();
    assert!(first.snapshot().is_none());
    assert!(second.snapshot().unwrap().clean());
    let (snapshot, value) = second.snapshot_with(|| {
        let nested = first.begin();
        drop(nested);
        31
    });
    assert!(snapshot.unwrap().clean());
    assert_eq!(value, 31);
    drop(writer);
    assert!(first.snapshot().unwrap().clean());
}

#[test]
fn unwinding_reader_leaves_writer_and_later_read_available() {
    let currency = TradeCurrency::default();
    let result =
        std::panic::catch_unwind(|| currency.snapshot_with(|| panic!("intentional reader unwind")));
    assert!(result.is_err());
    let writer = currency.begin();
    assert!(currency.snapshot().is_none());
    drop(writer);
    assert!(currency.snapshot().unwrap().clean());
}
