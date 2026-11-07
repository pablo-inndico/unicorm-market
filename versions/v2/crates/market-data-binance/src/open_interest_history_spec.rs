use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use super::super::open_interest_history::{
    HistoricalOpenInterestRequest, HistoricalRequestProjection,
    HistoricalRequestProjectionAuthority, batch_loss_envelope_for_test,
    charged_historical_row_bytes, parse_historical_open_interest_response,
};

fn request() -> HistoricalOpenInterestRequest {
    HistoricalOpenInterestRequest {
        symbol: "BTCUSDT".to_owned(),
        period: "5m".to_owned(),
        limit: 30,
        future_tolerance_us: 1_000_000,
        source_revision: 7,
        source_fingerprint: 11,
        sampler_generation: 3,
        request_sequence: 5,
    }
}

#[test]
fn parser_sorts_and_preserves_provider_reported_values_without_calling_them_notional() {
    let body = r#"[
        {"symbol":"BTCUSDT","sumOpenInterest":"12.5","sumOpenInterestValue":"102.25","timestamp":2000},
        {"symbol":"BTCUSDT","sumOpenInterest":"0","sumOpenInterestValue":"0","timestamp":1000}
    ]"#;
    let batch = parse_historical_open_interest_response(body, &request(), 2_500_000, 3_000_000)
        .expect("valid historical batch");

    assert_eq!(batch.rows.len(), 2);
    assert_eq!(batch.rows[0].period_end_us, 1_000_000);
    assert_eq!(batch.rows[0].open_interest_compatibility_base, 0.0);
    assert_eq!(batch.rows[0].provider_reported_value, 0.0);
    assert_eq!(batch.rows[1].period_end_us, 2_000_000);
    assert_eq!(batch.rows[1].open_interest_compatibility_base, 12.5);
    assert_eq!(batch.rows[1].provider_reported_value, 102.25);
    assert_eq!(batch.received_at_us, 3_000_000);
}

#[test]
fn parser_rejects_wrong_identity_duplicates_invalid_values_and_excess_rows() {
    let cases = [
        r#"[{"symbol":"ETHUSDT","sumOpenInterest":"1","sumOpenInterestValue":"2","timestamp":1000}]"#.to_owned(),
        r#"[{"symbol":"BTCUSDT","sumOpenInterest":"-1","sumOpenInterestValue":"2","timestamp":1000}]"#.to_owned(),
        r#"[{"symbol":"BTCUSDT","sumOpenInterest":"NaN","sumOpenInterestValue":"2","timestamp":1000}]"#.to_owned(),
        r#"[{"symbol":"BTCUSDT","sumOpenInterest":"1","sumOpenInterestValue":"2","timestamp":1000},{"symbol":"BTCUSDT","sumOpenInterest":"1","sumOpenInterestValue":"2","timestamp":1000}]"#.to_owned(),
    ];
    for body in cases {
        assert!(
            parse_historical_open_interest_response(&body, &request(), 1_000_000, 1_500_000)
                .is_err()
        );
    }

    let row =
        r#"{"symbol":"BTCUSDT","sumOpenInterest":"1","sumOpenInterestValue":"2","timestamp":1000}"#;
    let too_many = format!(
        "[{}]",
        std::iter::repeat_n(row, 31).collect::<Vec<_>>().join(",")
    );
    assert!(
        parse_historical_open_interest_response(&too_many, &request(), 1_000_000, 1_500_000)
            .is_err()
    );
}

#[test]
fn charged_row_boundary_is_exact() {
    let fixed =
        std::mem::size_of::<super::super::open_interest_history::HistoricalOpenInterestRow>();
    assert_eq!(charged_historical_row_bytes(256 - fixed - 2, 2), Some(256));
    assert_eq!(charged_historical_row_bytes(257 - fixed - 2, 2), None);
}

#[test]
fn dropped_batch_envelope_counts_every_row_once_and_disarms_on_delivery() {
    for rows in [1, 7, 30] {
        let dropped = Arc::new(AtomicU64::new(0));
        drop(batch_loss_envelope_for_test(rows, Arc::clone(&dropped)));
        assert_eq!(
            dropped.load(std::sync::atomic::Ordering::Acquire),
            rows as u64
        );
    }

    let dropped = Arc::new(AtomicU64::new(0));
    let envelope = batch_loss_envelope_for_test(7, Arc::clone(&dropped));
    let batch = envelope.into_batch();
    assert_eq!(batch.rows.len(), 7);
    drop(batch);
    assert_eq!(dropped.load(std::sync::atomic::Ordering::Acquire), 0);
}

#[test]
fn dropped_batch_row_counter_saturates_instead_of_wrapping() {
    let dropped = Arc::new(AtomicU64::new(u64::MAX - 2));

    drop(batch_loss_envelope_for_test(7, Arc::clone(&dropped)));

    assert_eq!(dropped.load(Ordering::Acquire), u64::MAX);
}

#[test]
fn historical_request_projection_rotates_as_one_coherent_snapshot() {
    let authority = HistoricalRequestProjectionAuthority::new(7, 11, 1_000_000);
    assert_eq!(
        authority.load().unwrap(),
        HistoricalRequestProjection {
            source_revision: 7,
            source_fingerprint: 11,
            future_tolerance_us: 1_000_000,
        }
    );

    authority.update(13, 17, 250_000).unwrap();

    assert_eq!(
        authority.load().unwrap(),
        HistoricalRequestProjection {
            source_revision: 13,
            source_fingerprint: 17,
            future_tolerance_us: 250_000,
        }
    );
}

#[test]
fn historical_request_projection_fails_bounded_when_contended() {
    let authority = HistoricalRequestProjectionAuthority::new(7, 11, 1_000_000);
    authority.force_sequence_for_test(1);

    assert_eq!(
        authority.load().unwrap_err(),
        "historical OI request projection contended"
    );
    assert_eq!(
        authority.update(13, 17, 250_000).unwrap_err(),
        "historical OI request projection contended"
    );
}
