//! The direction owner measures after acceptance and can never hold it up.
use std::sync::Arc;
use std::sync::atomic::Ordering;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};
use v2_runtime_core::{BookLevel, BookValidity, EvidenceSnapshot, MarketStateSnapshot};

use super::*;

pub(crate) const T0: u64 = 1_796_774_400_000_000;

pub(crate) fn operation(text: &str) -> Arc<OperationSnapshot> {
    OperationCandidate::parse(text).unwrap().accept(1).unwrap()
}

/// A valid two-sided book last updated `after_us` after `T0`.
pub(crate) fn market(after_us: u64) -> MarketStateSnapshot {
    let level = |price, quantity| BookLevel { price, quantity };
    MarketStateSnapshot {
        symbol: "BTCUSDT".into(),
        validity: BookValidity::Valid,
        last_exchange_time_us: T0 + after_us,
        last_receive_time_us: T0 + after_us + 40_000,
        bids: vec![level(99.98, 2.0)].into(),
        asks: vec![level(100.02, 3.0)].into(),
        ..MarketStateSnapshot::default()
    }
}

#[test]
fn with_the_mode_off_there_is_no_owner_at_all() {
    assert!(DirectionOwner::start(operation("")).is_none());
    assert!(DirectionOwner::start(operation("direction.mode = off")).is_none());
    assert!(DirectionOwner::start(operation("direction.mode = measure")).is_some());
}
