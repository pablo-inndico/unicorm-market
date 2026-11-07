use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use crate::FuturesMarketFamily;
use crate::rpi_depth::{
    RPI_SOURCE_QUEUE_BYTE_CAPACITY, RpiDepthIdentity, RpiDepthMetadataEndpoint,
    RpiDepthMetadataFilter, RpiDepthPayload, RpiDepthQueueError, RpiDepthSnapshot,
    RpiGenerationAddresses, RpiRestRequestKind, RpiTransportPolicy, bounded_payload_channel,
    delta_reaches_snapshot, select_generation_address,
};
use v2_runtime_core::InstrumentGrid;

fn address(last_octet: u8) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, last_octet)), 443)
}

#[test]
fn pre_snapshot_deltas_are_discarded_before_the_first_published_ordinal() {
    assert!(!delta_reaches_snapshot(99, 100));
    assert!(delta_reaches_snapshot(100, 100));
    assert!(delta_reaches_snapshot(101, 100));
}

#[test]
fn default_transport_policy_freezes_absolute_bounds() {
    let policy = RpiTransportPolicy::default();

    assert_eq!(policy.connect_timeout, Duration::from_millis(250));
    assert_eq!(policy.establishment_timeout, Duration::from_millis(750));
    assert_eq!(policy.request_timeout, Duration::from_millis(750));
    assert_eq!(policy.established_read_timeout, Duration::from_secs(1));
    assert_eq!(policy.max_response_bytes, 4 * 1024 * 1024);
}

#[test]
fn one_deterministic_address_is_selected_for_the_complete_generation() {
    let resolved = RpiGenerationAddresses::new(vec![address(1), address(2)]).expect("addresses");

    let first = resolved.select(7).expect("generation address");
    assert_eq!(first, resolved.select(7).expect("same generation"));
    assert_ne!(
        first,
        resolved.select(8).expect("new generation may rotate")
    );
    assert_eq!(select_generation_address(resolved.all(), 7), Some(first));
}

#[test]
fn empty_or_duplicate_resolver_output_fails_closed() {
    assert!(RpiGenerationAddresses::new(vec![]).is_err());
    assert!(RpiGenerationAddresses::new(vec![address(1), address(1)]).is_err());
}

#[test]
fn provider_weight_is_exact_per_actual_request_kind() {
    assert_eq!(RpiRestRequestKind::ExchangeInfo.weight(), 1);
    assert_eq!(RpiRestRequestKind::Snapshot.weight(), 20);
}

#[test]
fn cancelled_generation_cannot_select_a_fallback_address() {
    let resolved = RpiGenerationAddresses::new(vec![address(1), address(2)]).expect("addresses");
    let cancelled = Arc::new(AtomicBool::new(true));

    assert!(resolved.select_if_active(9, &cancelled).is_none());
}

#[test]
fn adapter_source_queue_is_bounded_by_items_and_retained_bytes() {
    let grid = InstrumentGrid::from_increments("0.10", "0.001").expect("grid");
    let payload = RpiDepthPayload::Snapshot(RpiDepthSnapshot {
        identity: RpiDepthIdentity {
            symbol: "BTCUSDT".to_owned(),
            pair: "BTCUSDT".to_owned(),
            market_family: FuturesMarketFamily::UsdM,
            source_revision: 1,
            source_fingerprint: 2,
        },
        last_update_id: 10,
        event_time_us: 11,
        transaction_time_us: 12,
        transport_receive_time_us: 13,
        admission_time_us: 14,
        source_generation: 1,
        apply_ordinal: 0,
        grid,
        metadata_fetch_time_us: 10,
        metadata_endpoint: RpiDepthMetadataEndpoint::UsdMExchangeInfo,
        price_filter: RpiDepthMetadataFilter::PriceFilterTickSize,
        quantity_filter: RpiDepthMetadataFilter::LotSizeStepSize,
        bids: vec![grid.parse_exact_level("100.0", "1.0").expect("bid")],
        asks: vec![grid.parse_exact_level("100.1", "1.0").expect("ask")],
        provider_hides_crossed_levels: true,
    });
    let charge = payload.charged_bytes();
    let (sender, receiver) = bounded_payload_channel(2, charge);

    assert!(sender.try_send(payload.clone()).is_ok());
    assert_eq!(
        sender.try_send(payload.clone()),
        Err(RpiDepthQueueError::Full)
    );
    assert_eq!(receiver.try_recv().expect("queued payload"), payload);
    assert!(sender.try_send(payload).is_ok());
}

#[test]
fn maximum_payload_flood_cannot_exceed_the_adapter_byte_budget() {
    let grid = InstrumentGrid::from_increments("0.10", "0.001").expect("grid");
    let bid = grid.parse_exact_level("100.0", "1.0").expect("bid");
    let ask = grid.parse_exact_level("100.1", "1.0").expect("ask");
    let payload = RpiDepthPayload::Snapshot(RpiDepthSnapshot {
        identity: RpiDepthIdentity {
            symbol: "BTCUSDT".to_owned(),
            pair: "BTCUSDT".to_owned(),
            market_family: FuturesMarketFamily::UsdM,
            source_revision: 1,
            source_fingerprint: 2,
        },
        last_update_id: 10,
        event_time_us: 11,
        transaction_time_us: 12,
        transport_receive_time_us: 13,
        admission_time_us: 14,
        source_generation: 1,
        apply_ordinal: 0,
        grid,
        metadata_fetch_time_us: 10,
        metadata_endpoint: RpiDepthMetadataEndpoint::UsdMExchangeInfo,
        price_filter: RpiDepthMetadataFilter::PriceFilterTickSize,
        quantity_filter: RpiDepthMetadataFilter::LotSizeStepSize,
        bids: vec![bid; 1_000],
        asks: vec![ask; 1_000],
        provider_hides_crossed_levels: true,
    });
    let charge = payload.charged_bytes();
    let expected_capacity = RPI_SOURCE_QUEUE_BYTE_CAPACITY / charge;
    let (sender, receiver) = bounded_payload_channel(2_048, RPI_SOURCE_QUEUE_BYTE_CAPACITY);

    let mut accepted = 0;
    for _ in 0..10_000 {
        match sender.try_send(payload.clone()) {
            Ok(()) => accepted += 1,
            Err(RpiDepthQueueError::Full) => break,
            Err(RpiDepthQueueError::Disconnected) => panic!("receiver remained alive"),
        }
    }

    assert_eq!(accepted, expected_capacity);
    assert_eq!(sender.try_send(payload), Err(RpiDepthQueueError::Full));
    for _ in 0..accepted {
        receiver.try_recv().expect("bounded queued payload");
    }
}
