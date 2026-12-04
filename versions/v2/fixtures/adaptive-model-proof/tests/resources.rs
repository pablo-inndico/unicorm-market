mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn an_oversized_native_loan_never_enters_the_learning_reserve() {
    let s = settings();
    let (mut i, c) = frame(&s, 4_000_000_000, 20, 10000., 1);
    let e = Arc::make_mut(&mut Arc::make_mut(&mut i).evidence.as_mut().unwrap().snapshot);
    e.derivatives.metrics.reserve_exact(100_000);
    assert!(i.requested_owned_bytes().unwrap() > 2 * 1024 * 1024);
    let mut r = AdaptiveRows::new(s).unwrap();
    assert_eq!(r.observe(i, &c), Err(InputReason::Capacity));
    assert!(r.rows().is_empty());
}
#[test]
fn applied_enabled_retention_must_exceed_the_label_horizon() {
    let s = settings();
    let mut c = s.candidate().clone();
    c.adaptive_model.retention_us = c.operation_horizon_us;
    assert!(v2_runtime_core::SettingsPort::new().apply(c).is_err());
}
