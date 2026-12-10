use super::*;
#[test]
#[ignore = "owned native file fixture; explicit artifact/resource admission required"]
fn native_f3_byte_exhaustion_never_materializes_or_consumes_item_capacity() {
    let mut f = Fixture::new();
    let r = f.recorder();
    let s = r.settings_snapshot().clone();
    let (input, _, _) = row(&s);
    let status = &r.families[usize::from(FAMILY.code() - 1)].status;
    status.bytes.store(status.byte_capacity, Ordering::Relaxed);
    assert_eq!(
        r.try_record_top_position_lazy(input, s, || panic!("byte-full context materialized")),
        ObservationAdmission::Full
    );
    assert_eq!(r.status(FAMILY).depth, 0);
    assert_eq!(r.status(FAMILY).bytes, status.byte_capacity);
    status.bytes.store(0, Ordering::Relaxed);
    assert_eq!(r.status(FAMILY).drops, 1);
    assert!(!f.close());
    f.cleanup();
}
#[test]
#[ignore = "owned native file fixture; explicit artifact/resource admission required"]
fn native_f3_invalid_context_releases_fixed_byte_and_item_reservations() {
    let mut f = Fixture::new();
    let r = f.recorder();
    let s = r.settings_snapshot().clone();
    let (input, metric, mut ctx) = row(&s);
    ctx.application_ordinal = 0;
    assert_eq!(
        r.try_record_top_position_lazy(input, s, || Some((metric, ctx))),
        ObservationAdmission::Unavailable
    );
    assert_eq!(r.status(FAMILY).depth, 0);
    assert_eq!(r.status(FAMILY).bytes, 0);
    assert!(!f.close());
    f.cleanup();
}
