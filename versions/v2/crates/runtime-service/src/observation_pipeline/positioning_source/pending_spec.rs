use super::super::fixture::{bound, response, settings};
use super::*;
#[test]
fn pending_response_keeps_the_original_arc_and_resource_charge_until_exact_ack() {
    let (port, s) = settings();
    let custody = PositioningCustody::new(s.clone(), 3).unwrap();
    let request = bound(&custody, 1);
    let r = response(request);
    let before = custody.health().unwrap().requested_bytes;
    let original = custody.peek_response(&r).unwrap();
    assert!(Arc::ptr_eq(&original, &s));
    let mut c = s.candidate().clone();
    c.leverage = 4.0;
    let next = port.apply(c).unwrap();
    custody.replace(next).unwrap();
    assert!(Arc::ptr_eq(&custody.peek_response(&r).unwrap(), &s));
    assert_eq!(custody.health().unwrap().bindings, 1);
    assert!(custody.health().unwrap().requested_bytes >= before);
    custody.acknowledge_response(&r).unwrap();
    assert_eq!(custody.health().unwrap().bindings, 0);
    assert_eq!(
        custody.acknowledge_response(&r),
        Err(PendingError::Identity)
    );
}
#[test]
fn notice_ack_is_exact_even_if_an_older_notice_arrives_after_peek() {
    let (_, s) = settings();
    let custody = PositioningCustody::new(s, 3).unwrap();
    let a = bound(&custody, 1);
    let b = bound(&custody, 2);
    custody.request_failed(b, GlobalAccountRequestFailure::Timeout);
    let seen = custody.peek_notice().unwrap().unwrap();
    assert_eq!(seen.request, b);
    custody.request_failed(a, GlobalAccountRequestFailure::Dns);
    custody
        .acknowledge_notice(seen.request, seen.outcome)
        .unwrap();
    assert_eq!(custody.peek_notice().unwrap().unwrap().request, a);
}
#[test]
fn poisoned_and_busy_custody_are_distinct_and_never_consume_a_binding() {
    let (_, s) = settings();
    let custody = PositioningCustody::new(s, 3).unwrap();
    let r = response(bound(&custody, 1));
    let guard = custody.state.lock().unwrap();
    assert_eq!(custody.acknowledge_response(&r), Err(PendingError::Busy));
    drop(guard);
    let _ = std::panic::catch_unwind(|| {
        let _guard = custody.state.lock().unwrap();
        panic!("owned poison fixture");
    });
    assert_eq!(
        custody.acknowledge_response(&r),
        Err(PendingError::Poisoned)
    );
}
