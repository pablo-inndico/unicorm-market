//! Isolated composition of the actual callbacks, without sockets or native storage.
use super::*;
use crate::observation_pipeline::rpi_depth_mapper::RpiDepthWorkItem;
use v2_market_observation::{
    DataClass, IdentityProvenance, MarketFamily, Observation, ObservationFamily as F,
    ObservationHeader, ObservationPayload, PairIdentity, ProviderSampleIdentity, RpiDepthDelta,
    RpiDepthObservation, SourceIdentity, SourceRoute, TradeSide, VenueId,
};
use v2_runtime_core::{InstrumentGrid, SettingsCandidate, SettingsPort};

#[test]
#[ignore = "owns the process-global joint collector; run by exact selector"]
fn normal_early_and_rpi_callbacks_pair_once_without_replacing_literal_timing() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    assert!(configure(settings.clone()));
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            F::ExecutedTrade,
            ProviderSampleIdentity::new(source, 1, 100, 101).unwrap(),
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.0,
            total_quantity: 1.0,
        },
    );
    let r = CONTEXT.get().unwrap();
    ordinary_begin(&settings, observation, 1);
    let normal = ordinary_guard(Instant::now(), true, None).unwrap();
    ordinary_end(37);
    assert_eq!(
        r.ordinary.lock().unwrap().pending.as_ref().unwrap().body,
        Some(37)
    );
    drop(normal);
    ordinary_complete(&None);
    ordinary_begin(&settings, observation, 2);
    let early = ordinary_guard(Instant::now(), true, None).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1));
    drop(early);
    ordinary_complete(&None);
    let item = RpiDepthWorkItem {
        observation: RpiDepthObservation::Delta(RpiDepthDelta {
            identity: source,
            event_time_us: 100,
            transaction_time_us: 100,
            first_update_id: 2,
            final_update_id: 2,
            previous_final_update_id: 1,
            transport_receive_time_us: 101,
            admission_time_us: 101,
            apply_ordinal: 1,
            grid: InstrumentGrid::from_increments("0.10", "0.001").unwrap(),
            grid_provenance: None,
            bids: Vec::new(),
            asks: Vec::new(),
        }),
        settings,
        charged_bytes: 0,
        admitted_at: Instant::now(),
    };
    drop(rpi_begin(&item).unwrap());
    let ordinary = r.ordinary.lock().unwrap();
    let rpi = r.rpi.lock().unwrap();
    let a = &ordinary.rows[state::index(F::ExecutedTrade)][0];
    let b = &rpi.rows[state::index(F::RpiDepth)][0];
    assert_eq!((a.completed, a.ended, a.early, b.completed), (2, 2, 1, 1));
    assert_eq!(
        (a.paired.count, b.paired.count),
        (2, 1),
        "paired ordinary normal/early and RPI coverage"
    );
    assert_eq!(
        (
            a.paired.invalid,
            b.paired.invalid,
            a.paired.missing,
            b.paired.missing,
            a.paired.regressed,
            b.paired.regressed
        ),
        (0, 0, 0, 0, 0, 0)
    );
    assert!(a.paired.worst_literal.unwrap().early);
    assert_eq!(a.paired.worst_literal.unwrap().ordinal, 2);
    assert_eq!(
        (ordinary.flags, rpi.flags, r.busy.load(Ordering::Acquire)),
        (0, 0, 0)
    );
    println!(
        "BODY_CLOCK_HOOKS ordinary={} rpi={}",
        a.paired.json(),
        b.paired.json()
    );
}
