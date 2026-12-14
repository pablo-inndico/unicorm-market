//! Public encoding cost with the original sole allocator and its existing TLS scope.
use crate::observation_pipeline_spec::count_local_handoff_allocations;
use std::{
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

struct OwnedProof {
    path: PathBuf,
    remove_on_drop: bool,
}
impl Drop for OwnedProof {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
static NEXT_PROOF: AtomicU64 = AtomicU64::new(0);
use v2_market_dataset::{RpiDepthRecord, decode_rpi_depth_segment, encode_rpi_depth_segment};
use v2_market_observation::{
    IdentityProvenance, MarketFamily, PairIdentity, RpiDepthDelta, RpiDepthGridEndpoint,
    RpiDepthGridFilter, RpiDepthGridProvenance, RpiDepthObservation, RpiDepthSnapshot,
    SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::{ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots};

fn delta() -> RpiDepthDelta {
    let side = |offset| {
        (0..2000)
            .map(|i| ExactBookLevel {
                price: PriceTicks(offset + (i * 197) % 2000),
                quantity: QuantityLots(i % 17),
            })
            .collect()
    };
    RpiDepthDelta {
        identity: SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::RpiDepth,
            IdentityProvenance::PayloadVerified,
            1,
            1,
            2,
        ),
        event_time_us: 1000,
        transaction_time_us: 990,
        first_update_id: 101,
        final_update_id: 101,
        previous_final_update_id: 100,
        transport_receive_time_us: 1010,
        admission_time_us: 1020,
        apply_ordinal: 1,
        grid: InstrumentGrid::from_increments("0.10", "0.001").unwrap(),
        grid_provenance: Some(RpiDepthGridProvenance {
            endpoint: RpiDepthGridEndpoint::BinanceUsdMExchangeInfo,
            market_family: MarketFamily::UsdM,
            symbol: PairIdentity::new("BTCUSDT").unwrap(),
            price_filter: RpiDepthGridFilter::PriceFilterTickSize,
            quantity_filter: RpiDepthGridFilter::LotSizeStepSize,
            metadata_fetch_time_us: 100,
            source_generation: 1,
        }),
        bids: side(1000),
        asks: side(5000),
    }
}

#[test]
fn maximum_rpi_encoding_avoids_per_level_membership_allocations() {
    const MAX_BYTES: usize = 256 * 1024;
    let records = [RpiDepthRecord::Observation(RpiDepthObservation::Delta(
        delta(),
    ))];
    // No fixture construction, decode, assertion or I/O is inside the TLS delta.
    let (encoded, calls) =
        count_local_handoff_allocations(|| encode_rpi_depth_segment(&records, MAX_BYTES).unwrap());
    assert_eq!(
        decode_rpi_depth_segment(&encoded, MAX_BYTES).unwrap(),
        records
    );
    let supplied = std::env::var_os("V2_RPI_VALIDATION_PROOF_PATH");
    let mut proof = OwnedProof {
        path: supplied.clone().map(PathBuf::from).unwrap_or_else(|| {
            std::env::temp_dir().join(format!(
                "v2-rpi-encoding-{}-{}.bin",
                std::process::id(),
                NEXT_PROOF.fetch_add(1, Ordering::Relaxed)
            ))
        }),
        remove_on_drop: false,
    };
    assert!(
        proof.path.is_absolute()
            && proof.path.starts_with(std::env::temp_dir())
            && !proof.path.exists()
    );
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&proof.path)
        .unwrap();
    // Only a file created by this test may be removed. Explicit proof paths remain caller-owned.
    proof.remove_on_drop = supplied.is_none();
    file.write_all(&encoded).unwrap();
    println!(
        "RPI_LEVEL_ENCODING allocations={calls} encoded_bytes={} roundtrip=true fixture_and_io_excluded=true",
        encoded.len()
    );
    // Existing public limits and errors remain part of the byte-order characterization.
    let mut over = delta();
    over.bids.push(over.bids[0]);
    assert_eq!(
        encode_rpi_depth_segment(
            &[RpiDepthRecord::Observation(RpiDepthObservation::Delta(
                over
            ))],
            MAX_BYTES
        )
        .unwrap_err(),
        "invalid RPI observation payload"
    );
    let d = delta();
    let mut snapshot = RpiDepthSnapshot {
        identity: d.identity,
        last_update_id: 100,
        event_time_us: d.event_time_us,
        transaction_time_us: d.transaction_time_us,
        transport_receive_time_us: d.transport_receive_time_us,
        admission_time_us: d.admission_time_us,
        apply_ordinal: 0,
        grid: d.grid,
        grid_provenance: d.grid_provenance,
        bids: d.bids[..1000].to_vec(),
        asks: d.asks[..1000].to_vec(),
        provider_hides_crossed_levels: true,
    };
    for level in snapshot.bids.iter_mut().chain(snapshot.asks.iter_mut()) {
        level.quantity = QuantityLots(1);
    }
    let exact = RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(snapshot.clone()));
    assert!(encode_rpi_depth_segment(&[exact], MAX_BYTES).is_ok());
    snapshot.bids.push(snapshot.bids[0]);
    assert_eq!(
        encode_rpi_depth_segment(
            &[RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(
                snapshot
            ))],
            MAX_BYTES
        )
        .unwrap_err(),
        "invalid RPI observation payload"
    );
    let mut crossed = delta();
    crossed.asks[0].price = crossed.bids[0].price;
    assert!(
        encode_rpi_depth_segment(
            &[RpiDepthRecord::Observation(RpiDepthObservation::Delta(
                crossed
            ))],
            MAX_BYTES
        )
        .is_ok()
    );
    let mut duplicate = delta();
    duplicate.bids[1999].price = duplicate.bids[0].price;
    assert_eq!(
        encode_rpi_depth_segment(
            &[RpiDepthRecord::Observation(RpiDepthObservation::Delta(
                duplicate
            ))],
            MAX_BYTES
        )
        .unwrap_err(),
        "invalid RPI observation payload"
    );
    assert!(
        calls > 0,
        "the existing allocator scope must observe real encoding storage"
    );
    assert!(
        calls <= 32,
        "RPI encoding must not allocate a membership tree per side: calls={calls}"
    );
}
