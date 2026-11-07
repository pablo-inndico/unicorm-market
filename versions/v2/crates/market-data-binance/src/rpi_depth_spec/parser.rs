use crate::FuturesMarketFamily;
use crate::rpi_depth::{
    RpiDepthErrorCode, RpiDepthIdentity, RpiDepthMetadata, RpiDepthParseContext, RpiDepthPayload,
    parse_rpi_delta, parse_rpi_instrument_grid, parse_rpi_snapshot, rpi_stream_name,
};

fn identity() -> RpiDepthIdentity {
    RpiDepthIdentity {
        symbol: "BTCUSDT".to_owned(),
        pair: "BTCUSDT".to_owned(),
        market_family: FuturesMarketFamily::UsdM,
        source_revision: 41,
        source_fingerprint: 73,
    }
}

fn context() -> RpiDepthParseContext {
    RpiDepthParseContext {
        identity: identity(),
        source_generation: 9,
        transport_receive_time_us: 1_700_000_000_010_000,
        admission_time_us: 1_700_000_000_011_000,
        apply_ordinal: 0,
    }
}

fn exchange_info() -> &'static [u8] {
    br#"{
      "symbols": [{
        "symbol": "BTCUSDT",
        "pair": "BTCUSDT",
        "contractType": "PERPETUAL",
        "quoteAsset": "USDT",
        "marginAsset": "USDT",
        "filters": [
          {"filterType":"PRICE_FILTER","tickSize":"0.10"},
          {"filterType":"LOT_SIZE","stepSize":"0.001"}
        ]
      }]
    }"#
}

fn metadata() -> RpiDepthMetadata {
    parse_rpi_instrument_grid(exchange_info(), &identity(), 1_699_999_999_000_000, 9)
        .expect("exact grid metadata")
}

fn snapshot() -> &'static [u8] {
    br#"{
      "lastUpdateId": 100,
      "E": 1700000000000,
      "T": 1700000000001,
      "bids": [["50000.10", "0.010"], ["50000.00", "0.000"]],
      "asks": [["50000.20", "0.020"]]
    }"#
}

fn delta() -> &'static [u8] {
    br#"{
      "e":"depthUpdate",
      "E":1700000000500,
      "T":1700000000499,
      "s":"BTCUSDT",
      "ps":"BTCUSDT",
      "st":"1",
      "U":101,
      "u":103,
      "pu":100,
      "b":[["50000.10","0.012"]],
      "a":[["50000.20","0.000"],["50000.30","0.006"]]
    }"#
}

#[test]
fn exchange_info_requires_one_exact_usdm_perpetual_grid() {
    let metadata = metadata();

    assert_eq!(metadata.grid.tick_size_units, 10_000_000);
    assert_eq!(metadata.grid.lot_size_units, 100_000);
    assert_eq!(metadata.symbol, "BTCUSDT");
    assert_eq!(metadata.pair, "BTCUSDT");
    assert_eq!(metadata.market_family, FuturesMarketFamily::UsdM);
    assert_eq!(metadata.metadata_fetch_time_us, 1_699_999_999_000_000);
    assert_eq!(metadata.source_generation, 9);
    assert_eq!(
        metadata.endpoint,
        crate::rpi_depth::RpiDepthMetadataEndpoint::UsdMExchangeInfo
    );
    assert_eq!(
        metadata.price_filter,
        crate::rpi_depth::RpiDepthMetadataFilter::PriceFilterTickSize
    );
    assert_eq!(
        metadata.quantity_filter,
        crate::rpi_depth::RpiDepthMetadataFilter::LotSizeStepSize
    );
}

#[test]
fn exchange_info_accepts_a_rest_body_above_the_websocket_frame_bound() {
    let padding = "x".repeat(crate::rpi_depth::MAX_RPI_FRAME_BYTES);
    let payload = format!(
        r#"{{"symbols":[{{"symbol":"BTCUSDT","pair":"BTCUSDT","contractType":"PERPETUAL","quoteAsset":"USDT","marginAsset":"USDT","padding":"{padding}","filters":[{{"filterType":"PRICE_FILTER","tickSize":"0.10"}},{{"filterType":"LOT_SIZE","stepSize":"0.001"}}]}}]}}"#
    );

    assert!(payload.len() > crate::rpi_depth::MAX_RPI_FRAME_BYTES);
    let metadata = parse_rpi_instrument_grid(payload.as_bytes(), &identity(), 1, 9)
        .expect("bounded REST body");
    assert_eq!(metadata.grid.tick_size_units, 10_000_000);
    assert_eq!(metadata.grid.lot_size_units, 100_000);
}

#[test]
fn exchange_info_rejects_a_body_above_the_rest_transport_bound() {
    let payload = vec![b' '; crate::rpi_depth::MAX_RPI_REST_BODY_BYTES + 1];

    assert_eq!(
        parse_rpi_instrument_grid(&payload, &identity(), 1, 9)
            .expect_err("oversized REST metadata")
            .code(),
        RpiDepthErrorCode::OversizedPayload
    );
}

#[test]
fn exchange_info_rejects_duplicate_symbol_or_filter_authority() {
    let duplicate_symbol = br#"{"symbols":[
      {"symbol":"BTCUSDT","pair":"BTCUSDT","contractType":"PERPETUAL","quoteAsset":"USDT","marginAsset":"USDT","filters":[{"filterType":"PRICE_FILTER","tickSize":"0.1"},{"filterType":"LOT_SIZE","stepSize":"0.001"}]},
      {"symbol":"BTCUSDT","pair":"BTCUSDT","contractType":"PERPETUAL","quoteAsset":"USDT","marginAsset":"USDT","filters":[{"filterType":"PRICE_FILTER","tickSize":"0.1"},{"filterType":"LOT_SIZE","stepSize":"0.001"}]}
    ]}"#;
    let duplicate_filter = br#"{"symbols":[{"symbol":"BTCUSDT","pair":"BTCUSDT","contractType":"PERPETUAL","quoteAsset":"USDT","marginAsset":"USDT","filters":[
      {"filterType":"PRICE_FILTER","tickSize":"0.1"},{"filterType":"PRICE_FILTER","tickSize":"0.2"},{"filterType":"LOT_SIZE","stepSize":"0.001"}
    ]}]}"#;

    assert_eq!(
        parse_rpi_instrument_grid(duplicate_symbol, &identity(), 1, 9)
            .expect_err("duplicate symbol")
            .code(),
        RpiDepthErrorCode::AmbiguousProviderMetadata
    );
    assert_eq!(
        parse_rpi_instrument_grid(duplicate_filter, &identity(), 1, 9)
            .expect_err("duplicate filter")
            .code(),
        RpiDepthErrorCode::AmbiguousProviderMetadata
    );
}

#[test]
fn exchange_info_rejects_wrong_family_pair_or_non_positive_increment() {
    for invalid in [
        exchange_info().replace(b"PERPETUAL", b"CURRENT_QUARTER"),
        exchange_info().replace(b"BTCUSDT", b"ETHUSDT"),
        exchange_info().replace(b"0.10", b"0.00"),
    ] {
        assert!(parse_rpi_instrument_grid(&invalid, &identity(), 1, 9).is_err());
    }
}

#[test]
fn subscription_name_is_route_exact_and_has_declared_cadence() {
    assert_eq!(rpi_stream_name("BTCUSDT"), "btcusdt@rpiDepth@500ms");
}

#[test]
fn rest_snapshot_retains_exact_levels_times_and_snapshot_ordinal_zero() {
    let metadata = metadata();
    let parsed = parse_rpi_snapshot(snapshot(), &metadata, &context()).expect("snapshot");
    let RpiDepthPayload::Snapshot(value) = parsed else {
        panic!("expected snapshot");
    };

    assert_eq!(value.last_update_id, 100);
    assert_eq!(value.event_time_us, 1_700_000_000_000_000);
    assert_eq!(value.transaction_time_us, 1_700_000_000_001_000);
    assert_eq!(value.source_generation, 9);
    assert_eq!(value.apply_ordinal, 0);
    assert_eq!(value.bids[0].price.0, 500_001);
    assert_eq!(value.bids[0].quantity.0, 10);
    assert!(value.provider_hides_crossed_levels);
}

#[test]
fn websocket_delta_retains_complete_sequence_and_two_local_times() {
    let metadata = metadata();
    let mut delta_context = context();
    delta_context.apply_ordinal = 1;
    let parsed = parse_rpi_delta(delta(), &metadata, &delta_context).expect("delta");
    let RpiDepthPayload::Delta(value) = parsed else {
        panic!("expected delta");
    };

    assert_eq!((value.first_update_id, value.final_update_id), (101, 103));
    assert_eq!(value.previous_final_update_id, 100);
    assert_eq!(value.transport_receive_time_us, 1_700_000_000_010_000);
    assert_eq!(value.admission_time_us, 1_700_000_000_011_000);
    assert_eq!(value.identity.source_revision, 41);
    assert_eq!(value.identity.source_fingerprint, 73);
}

#[test]
fn payload_parser_rejects_metadata_from_another_generation() {
    let metadata = metadata();
    let mut wrong_generation = context();
    wrong_generation.source_generation = 10;

    assert_eq!(
        parse_rpi_snapshot(snapshot(), &metadata, &wrong_generation)
            .expect_err("metadata generation mismatch")
            .code(),
        RpiDepthErrorCode::IdentityMismatch
    );
    assert!(parse_rpi_instrument_grid(exchange_info(), &identity(), 0, 9).is_err());
}

#[test]
fn websocket_delta_fails_closed_on_event_symbol_pair_or_family_mismatch() {
    for invalid in [
        delta().replace(b"depthUpdate", b"aggTrade___"),
        delta().replace(b"BTCUSDT", b"ETHUSDT"),
        delta().replace(b"\"st\":\"1\"", b"\"st\":\"2\""),
    ] {
        assert!(parse_rpi_delta(&invalid, &metadata(), &context()).is_err());
    }
}

#[test]
fn parser_rejects_off_grid_negative_duplicate_and_oversized_levels() {
    let metadata = metadata();
    let off_grid = delta().replace(b"50000.10", b"50000.11");
    let negative = delta().replace(b"0.012", b"-0.012");
    let duplicate = delta().replace(
        b"[[\"50000.10\",\"0.012\"]]",
        b"[[\"50000.10\",\"0.012\"],[\"50000.10\",\"0.013\"]]",
    );
    let mut oversized = br#"{"e":"depthUpdate","E":1,"T":1,"s":"BTCUSDT","ps":"BTCUSDT","st":"1","U":1,"u":1,"pu":0,"b":["#.to_vec();
    for index in 0..2_001 {
        if index > 0 {
            oversized.push(b',');
        }
        oversized.extend_from_slice(br#"["50000.10","0.001"]"#);
    }
    oversized.extend_from_slice(br#"],"a":[]}"#);

    for invalid in [&off_grid, &negative, &duplicate, &oversized] {
        assert!(parse_rpi_delta(invalid, &metadata, &context()).is_err());
    }
}

#[test]
fn charged_bytes_include_dynamic_level_capacity_and_are_bounded() {
    let metadata = metadata();
    let mut context = context();
    context.apply_ordinal = 1;
    let parsed = parse_rpi_delta(delta(), &metadata, &context).expect("delta");

    assert!(parsed.charged_bytes() >= std::mem::size_of_val(&parsed));
    assert!(parsed.charged_bytes() <= crate::rpi_depth::MAX_RPI_FRAME_BYTES);
}

#[test]
fn coin_m_rpi_route_is_explicitly_unsupported() {
    let mut unsupported = identity();
    unsupported.market_family = FuturesMarketFamily::CoinM;

    assert_eq!(
        parse_rpi_instrument_grid(exchange_info(), &unsupported, 1, 9)
            .expect_err("unsupported route")
            .code(),
        RpiDepthErrorCode::UnsupportedRoute
    );
}

trait ReplaceBytes {
    fn replace(&self, from: &[u8], to: &[u8]) -> Vec<u8>;
}

impl ReplaceBytes for [u8] {
    fn replace(&self, from: &[u8], to: &[u8]) -> Vec<u8> {
        self.split(|_| false)
            .next()
            .map(|_| {
                let mut output = Vec::with_capacity(self.len());
                let mut cursor = 0;
                while let Some(offset) = self[cursor..]
                    .windows(from.len())
                    .position(|window| window == from)
                {
                    output.extend_from_slice(&self[cursor..cursor + offset]);
                    output.extend_from_slice(to);
                    cursor += offset + from.len();
                }
                output.extend_from_slice(&self[cursor..]);
                output
            })
            .unwrap_or_default()
    }
}
