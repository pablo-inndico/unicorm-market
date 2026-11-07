use super::super::*;

#[test]
fn source_clone_keeps_audit_sender_and_fallback_fence_until_final_teardown() {
    let (ingress, receiver) =
        OpenInterestAuditIngress::bounded(4, CaptureBindingAuthority::default());
    let source = ingress.clone();
    let probe = ingress.release_probe();
    drop(receiver);
    drop(ingress);
    assert!(!probe.is_released());
    drop(source);
    assert!(probe.is_released());
}
