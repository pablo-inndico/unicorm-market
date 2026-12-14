use latency_profile_comparison::{MAX_ROW_BYTES, MAX_SAMPLES, pack_row};
use serde_json::json;
#[test]
fn oversized_row_is_refused_before_retention() {
    assert_eq!(pack_row(json!({"reason":"x".repeat(MAX_ROW_BYTES)})), Err("ROW_BUDGET"));
}
#[test]
fn retained_rows_have_a_fixed_payload_bound() {
    let row = pack_row(json!({"reason":"x".repeat(MAX_ROW_BYTES-32)})).unwrap();
    assert!(row.len()<=MAX_ROW_BYTES);
    let rows=(0..MAX_SAMPLES).map(|_|row.clone()).collect::<Vec<_>>();
    assert!(rows.iter().map(|r|r.len()).sum::<usize>()<=1_228_800);
}
