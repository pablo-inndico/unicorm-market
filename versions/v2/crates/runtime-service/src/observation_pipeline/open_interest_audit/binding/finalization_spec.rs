use super::*;

#[test]
fn fatal_before_cut_invalidates_only_affected_enabled_families() {
    let state = FinalizationState::default();
    let generation = state.next_generation().unwrap();
    let mut permit = state.permit(generation);
    state.fail(0b101);
    assert_eq!(permit.seal(0b011), 0b001);
}

#[test]
fn fatal_after_cut_preserves_same_generation_but_invalidates_future_epoch() {
    let state = FinalizationState::default();
    let a = state.next_generation().unwrap();
    let mut permit = state.permit(a);
    assert_eq!(permit.seal(ALL), 0);
    state.fail(0b10);
    assert_eq!(permit.seal(ALL), 0);
    let b = state.next_generation().unwrap();
    assert_eq!(state.permit(b).seal(0b101), 0b101);
}

#[test]
fn ordinary_epoch_rotation_is_clean_without_owner_fatal() {
    let state = FinalizationState::default();
    let a = state.next_generation().unwrap();
    assert_eq!(state.permit(a).seal(ALL), 0);
    let b = state.next_generation().unwrap();
    assert_eq!(state.permit(b).seal(ALL), 0);
    assert_eq!(
        state.permit(a).seal(0b11),
        0b11,
        "mismatched permits fail closed"
    );
}

#[test]
fn generation_exhaustion_never_wraps_or_reuses_capability() {
    let state = FinalizationState(Arc::new(AtomicU64::new(MAX_GENERATION << SHIFT)));
    assert_eq!(state.next_generation(), None);
    assert_eq!(state.0.load(Ordering::Acquire) >> SHIFT, MAX_GENERATION);
}

#[test]
fn concurrent_install_and_fatal_never_drop_the_fatal_signal() {
    for _ in 0..32 {
        let state = FinalizationState::default();
        let a = state.next_generation().unwrap();
        assert_eq!(state.permit(a).seal(ALL), 0);
        let peer = state.clone();
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let ready = barrier.clone();
        let actor = std::thread::spawn(move || {
            ready.wait();
            peer.fail(0b10);
        });
        barrier.wait();
        let b = state.next_generation().unwrap();
        actor.join().unwrap();
        assert_ne!(state.permit(b).seal(ALL) & 0b10, 0);
    }
}
