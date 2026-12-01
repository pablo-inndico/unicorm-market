use super::*;
#[test]
fn expired_request_refuses_before_connecting_any_socket() {
    let client = UnixOperatorClient {
        socket: PathBuf::from("/private/tmp/no-operator-connection-needed"),
    };
    let result = client.request_at("SNAPSHOT", Instant::now() - Duration::from_secs(1));
    assert!(result.unwrap_err().contains("deadline"));
}
#[test]
fn representative_l1000_frame_preserves_existing_decoder_and_fits_resource_policy() {
    let mut value =
        super::super::offline_snapshot("runtime alive; operator detached safely".into());
    value.instrument_grid_version = v2_runtime_core::INSTRUMENT_GRID_SCHEMA_VERSION;
    value.market_visual.bids = (1..=1000)
        .map(|n| v2_runtime_core::MarketVisualLevel {
            price: 10000.0 - n as f64,
            quantity: 1.0,
            cumulative_quote: n as f64,
        })
        .collect();
    value.market_visual.asks = (1..=1000)
        .map(|n| v2_runtime_core::MarketVisualLevel {
            price: 10000.0 + n as f64,
            quantity: 1.0,
            cumulative_quote: n as f64,
        })
        .collect();
    let wire = v2_runtime_core::encode_operator_snapshot(&value);
    assert!(wire.len() < super::super::exchange::MAX_REPLY_BYTES);
    let restored = decode_runtime_response(&wire).unwrap();
    assert_eq!(restored.market_visual.bids, value.market_visual.bids);
    assert_eq!(restored.market_visual.asks, value.market_visual.asks);
    assert_eq!(v2_runtime_core::encode_operator_snapshot(&restored), wire);
}

#[test]
fn completed_decode_after_deadline_is_not_a_valid_new_receipt() {
    let mut value = super::super::offline_snapshot("runtime alive".into());
    value.instrument_grid_version = v2_runtime_core::INSTRUMENT_GRID_SCHEMA_VERSION;
    let wire = v2_runtime_core::encode_operator_snapshot(&value);
    assert!(decode_runtime_response(&wire).is_ok());
    let first = Instant::now();
    let mut clocks = [first, first + Duration::from_millis(101)].into_iter();
    let result = decode_at(&wire, first + Duration::from_millis(100), || {
        clocks.next().unwrap()
    });
    assert!(result.unwrap_err().contains("deadline"));
}
