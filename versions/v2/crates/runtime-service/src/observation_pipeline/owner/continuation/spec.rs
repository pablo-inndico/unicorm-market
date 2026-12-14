use super::*;
#[test]
fn compact_prefix_preserves_both_zero_bits_optional_presence_and_missing_flag() {
    for total in [0.0f64, -0.0, 1.5] {
        for rpi in [None, Some(0.0f64), Some(-0.0), Some(1.5)] {
            for missing in [false, true] {
                let row = RpiContinuationRow {
                    receive_time_us: u64::MAX,
                    total_quantity: total,
                    rpi_quantity: rpi,
                    missing_provider_quantity: missing,
                };
                let round = RpiContinuationRow::from(PrefixRow::from(row));
                assert_eq!(round.receive_time_us, row.receive_time_us);
                assert_eq!(round.total_quantity.to_bits(), total.to_bits());
                assert_eq!(round.rpi_quantity.map(f64::to_bits), rpi.map(f64::to_bits));
                assert_eq!(round.missing_provider_quantity, missing);
            }
        }
    }
}
#[test]
fn fixed_capture_and_actual_compact_prefix_have_explicit_structural_bounds() {
    assert_eq!(std::mem::size_of::<PrefixRow>(), 32);
    assert_eq!(2048 * std::mem::size_of::<PrefixRow>(), 65_536);
    assert!(std::mem::size_of::<ParentCapture>() + 65_536 < 256 * 1024);
    // Excludes shared Settings heaps, existing weak-directory/control heaps,
    // actual child buffers/queues/stacks/allocator and total RSS.
}
