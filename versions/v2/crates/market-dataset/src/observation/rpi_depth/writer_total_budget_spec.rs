//! Actual warmed storage plus newly retained rows must share one byte budget.
use super::*;
use crate::{BaseCaptureRunId, decode_rpi_depth_segment};
use std::mem::size_of;
use v2_market_observation::{RpiDepthLossCause, RpiDepthLossLineage};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn record(n: u64) -> super::super::RpiDepthRecord {
    super::super::RpiDepthRecord::Loss(RpiDepthLossLineage {
        cause: RpiDepthLossCause::InvalidSnapshot,
        expected_previous_u: None,
        observed_pu: None,
        observed_first_u: None,
        observed_final_u: None,
        snapshot_update_id: Some(100 + n),
        source_generation: 1,
        apply_ordinal: n,
        transport_receive_time_us: 1000 + n,
        admission_time_us: 1010 + n,
    })
}
fn message(n: u64) -> RecorderMessage {
    let row = super::super::encode_rpi_depth_row(&record(n)).unwrap();
    let charge = row.capacity() + size_of::<RecorderMessage>() + 4;
    RecorderMessage {
        row,
        charge,
        admission_time_us: 1010 + n,
        flush_before: false,
    }
}

#[test]
fn warmed_buffer_and_queued_allocations_share_the_original_total_bound() {
    let root =
        Root(std::env::temp_dir().join(format!("v2-rpi-total-budget-{}", std::process::id())));
    fs::create_dir(&root.0).unwrap();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let base = BaseCaptureRunId::new("total-budget").unwrap();
    let config = super::super::RpiDepthRecorderConfig {
        item_capacity: 128,
        byte_capacity: 8192,
        segment_max_bytes: 4096,
        retention_segments: 2,
        loss_lineage_capacity: 4,
    };
    let state = RecorderState::new(config);
    let mut active = ActiveSegment::new(config.segment_max_bytes);
    let records: Vec<_> = (1..=24).map(record).collect();
    for n in 1..=24 {
        let message = message(n);
        assert!(state.reserve(message.charge).is_ok());
        active.push(message, config.segment_max_bytes).unwrap();
    }
    let mut retained = VecDeque::new();
    flush(
        &root.0,
        "run-total-budget",
        &base,
        &settings,
        &state,
        &mut active,
        &mut retained,
        &mut 0,
        None,
    )
    .unwrap();
    let physical = fs::read(&retained.back().unwrap().data).unwrap();
    assert_eq!(
        decode_rpi_depth_segment(&physical, config.segment_max_bytes).unwrap(),
        records
    );
    assert_eq!(
        (
            state.pressure(true).depth,
            state.pressure(true).retained_bytes
        ),
        (0, 0)
    );
    let mut queued = Vec::with_capacity(config.item_capacity);
    for n in 100..100 + config.item_capacity as u64 {
        let message = message(n);
        if state.reserve(message.charge).is_err() {
            break;
        }
        queued.push(message);
    }
    let row_bytes: usize = queued.iter().map(|message| message.row.capacity()).sum();
    let pressure = state.pressure(true);
    let persistent = active.bytes.capacity();
    println!(
        "RPI_TOTAL_BUDGET buffer={persistent} actual_rows={row_bytes} row_credit={} items={} total={} limit={}",
        pressure.retained_bytes,
        queued.len(),
        persistent + row_bytes,
        config.byte_capacity
    );
    assert!(
        queued.len() < config.item_capacity,
        "byte limit must precede item exhaustion"
    );
    assert!(
        persistent + row_bytes <= config.byte_capacity,
        "warmed buffer plus actual queued row allocations exceed total byte budget"
    );
    assert!(
        persistent + pressure.retained_bytes <= config.byte_capacity,
        "conservative custody must fund the persistent buffer"
    );
    let released: usize = queued.iter().map(|message| message.charge).sum();
    state.release(released, queued.len());
    drop(queued);
    assert_eq!(state.pressure(true).retained_bytes, 0);
}

#[test]
fn pending_input_uses_actual_capacity_and_release_keeps_the_item_until_commitment() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let identity = v2_market_observation::SourceIdentity::new(
        v2_market_observation::VenueId::Binance,
        v2_market_observation::MarketFamily::UsdM,
        v2_market_observation::PairIdentity::new("BTCUSDT").unwrap(),
        v2_market_observation::SourceRoute::RpiDepth,
        v2_market_observation::IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let grid = v2_runtime_core::InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let mut bids = Vec::with_capacity(1000);
    bids.push(v2_runtime_core::ExactBookLevel {
        price: v2_runtime_core::PriceTicks(1000),
        quantity: v2_runtime_core::QuantityLots(1),
    });
    let input = super::super::RpiDepthRecord::Observation(
        v2_market_observation::RpiDepthObservation::Snapshot(
            v2_market_observation::RpiDepthSnapshot {
                identity,
                last_update_id: 100,
                event_time_us: 1000,
                transaction_time_us: 999,
                transport_receive_time_us: 1001,
                admission_time_us: 1002,
                apply_ordinal: 0,
                grid,
                grid_provenance: Some(v2_market_observation::RpiDepthGridProvenance {
                    endpoint: v2_market_observation::RpiDepthGridEndpoint::BinanceUsdMExchangeInfo,
                    market_family: identity.market_family,
                    symbol: identity.pair,
                    price_filter: v2_market_observation::RpiDepthGridFilter::PriceFilterTickSize,
                    quantity_filter: v2_market_observation::RpiDepthGridFilter::LotSizeStepSize,
                    metadata_fetch_time_us: 990,
                    source_generation: 1,
                }),
                bids,
                asks: Vec::new(),
                provider_hides_crossed_levels: true,
            },
        ),
    );
    let plan = super::super::record::encoding_plan(&input).unwrap();
    assert_eq!(
        plan.input_bytes,
        1000 * size_of::<v2_runtime_core::ExactBookLevel>()
    );
    let config = super::super::RpiDepthRecorderConfig {
        item_capacity: 8,
        byte_capacity: 65536,
        segment_max_bytes: 4096,
        retention_segments: 2,
        loss_lineage_capacity: 8,
    };
    let state = RecorderState::new(config);
    let charge = plan.encoded_bytes + size_of::<RecorderMessage>() + 4;
    let mut refused = input.clone();
    if let super::super::RpiDepthRecord::Observation(
        v2_market_observation::RpiDepthObservation::Snapshot(v),
    ) = &mut refused
    {
        v.bids.reserve_exact(999);
    }
    let refused_plan = super::super::record::encoding_plan(&refused).unwrap();
    let mut permit = state
        .reserve_record(input, charge, plan.input_bytes)
        .unwrap_or_else(|_| panic!("input fits"));
    assert_eq!(
        state.pressure(true).retained_bytes,
        charge + plan.input_bytes
    );
    let row =
        super::super::record::encode_prevalidated_row(permit.record(), plan.encoded_bytes).unwrap();
    permit.release_input();
    assert_eq!(
        (
            state.pressure(true).depth,
            state.pressure(true).retained_bytes
        ),
        (1, charge)
    );
    drop(row);
    drop(permit);
    assert_eq!(
        (
            state.pressure(true).depth,
            state.pressure(true).retained_bytes
        ),
        (0, 0)
    );
    let too_small = RecorderState::new(super::super::RpiDepthRecorderConfig {
        byte_capacity: 8192,
        ..config
    });
    assert!(
        too_small
            .reserve_record(refused, charge, refused_plan.input_bytes)
            .is_err()
    );
    assert_eq!(
        (
            too_small.pressure(true).depth,
            too_small.pressure(true).retained_bytes
        ),
        (0, 0)
    );
}

#[test]
fn unwind_keeps_credit_until_encoded_output_is_destroyed_then_rolls_back_once() {
    struct OutputWitness<'a> {
        row: &'a Vec<u8>,
        state: &'a RecorderState,
        charge: usize,
    }
    impl Drop for OutputWitness<'_> {
        fn drop(&mut self) {
            assert!(!self.row.is_empty());
            assert_eq!(
                (
                    self.state.pressure(true).depth,
                    self.state.pressure(true).retained_bytes
                ),
                (1, self.charge)
            );
        }
    }
    let state = RecorderState::new(super::super::RpiDepthRecorderConfig {
        item_capacity: 8,
        byte_capacity: 8192,
        segment_max_bytes: 4096,
        retention_segments: 2,
        loss_lineage_capacity: 8,
    });
    let plan = super::super::record::encoding_plan(&record(1)).unwrap();
    let charge = plan.encoded_bytes + size_of::<RecorderMessage>() + 4;
    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let permit = state
            .reserve_record(record(1), charge, 0)
            .unwrap_or_else(|_| panic!("row fits"));
        let row =
            super::super::record::encode_prevalidated_row(permit.record(), plan.encoded_bytes)
                .unwrap();
        let _witness = OutputWitness {
            row: &row,
            state: &state,
            charge,
        };
        panic!("owned unwind control");
    }));
    assert!(unwind.is_err());
    assert_eq!(
        (
            state.pressure(true).depth,
            state.pressure(true).retained_bytes
        ),
        (0, 0)
    );
}
