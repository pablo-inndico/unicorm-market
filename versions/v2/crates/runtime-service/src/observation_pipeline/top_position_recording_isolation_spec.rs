//! Actual full-size blocked F3 recorder, live owner and independent base persistence.
use super::*;
use crate::observation_pipeline::linked_recorder_supervisor::LinkedRecorderState;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use v2_market_dataset::{
    BaseCaptureRunId, ObservationLossCause, ObservationLossLineage, ObservationRecorderSet,
    RecorderTestGate, read_observation_family,
};
use v2_market_observation::{DataClass, LimitationCode as L, SourceRoute, TradeSide};
const F3: ObservationFamily = ObservationFamily::TopTraderPositionRatio;
#[path = "top_position_recording_isolation_fixture.rs"]
mod fixture;
use fixture::{Fixture, files};
#[test]
#[ignore = "owned real F3/base recorder fixture; exact source/artifact/resource admission required"]
fn blocked_f3_recording_keeps_live_change_trade_and_base_persistence_healthy() {
    let mut f = Fixture::new();
    let settings = f.state().settings.clone();
    let end = crate::now_us() - 1000;
    let mut facts = Vec::with_capacity(35);
    for n in 1..=35_u64 {
        let period = if n == 1 { end - 300_000_000 } else { end };
        let ratio = if n == 1 {
            1.0
        } else if n == 2 {
            4.0
        } else {
            5.0
        };
        let mut v = observation(&settings, false);
        v.header.sample.event_time_us = period;
        v.header.sample.receive_time_us = end + n * 10;
        let ObservationPayload::TopTraderPositionRatioDetails(ref mut d) = v.payload else {
            unreachable!()
        };
        d.request_started_us = end + n * 10 - 1;
        d.period_end_us = period;
        d.request_sequence = n;
        d.long_short_ratio = ratio;
        f.process(v, true);
        facts.push(v);
    }
    let mut peer = observation(&settings, false);
    peer.header.family = ObservationFamily::ExecutedTrade;
    peer.header.data_class = DataClass::DirectMarketEvent;
    peer.header.sample.source.route = SourceRoute::FuturesPublicTrade;
    peer.payload = ObservationPayload::ExecutedTrade {
        side: TradeSide::Buy,
        price: 100.0,
        total_quantity: 1.0,
    };
    let mut peers = Vec::with_capacity(64);
    for sequence in 1..=64_u64 {
        let now = crate::now_us();
        peer.header.sample.provider_sequence = sequence;
        peer.header.sample.event_time_us = now - 1;
        peer.header.sample.receive_time_us = now;
        f.process(peer, true);
        peers.push(peer);
    }
    let status = f.recorder.as_ref().unwrap().status(F3);
    assert_eq!((status.capacity, status.byte_capacity), (32, 512 * 1024));
    assert_eq!(
        (
            status.depth,
            status.high_water,
            status.bytes,
            status.byte_high_water
        ),
        (32, 32, 512 * 1024, 512 * 1024)
    );
    assert_eq!(
        (status.drops, status.records, status.lineage_overflow),
        (3, 0, 0)
    );
    f.base_progress_while_f3_blocked();
    f.state().publish();
    let snapshot = f.state().cache.try_snapshot().unwrap();
    let p = snapshot.top_position.as_ref().unwrap();
    assert_eq!(
        (p.raw.availability, p.change.availability),
        (A::Authoritative, A::Authoritative)
    );
    assert_eq!(
        (
            p.raw.reported_receipts,
            p.raw.distinct_periods,
            p.change.series.value
        ),
        (35, 2, Some(4.0))
    );
    assert_eq!(p.change.series.current.unwrap().fact, p.raw.latest.unwrap());
    let family = &snapshot.families[usize::from(F3.code() - 1)];
    assert_eq!(
        (
            family.observed,
            family.lost,
            family.telemetry.recorder_drops
        ),
        (35, 0, 3)
    );
    assert_eq!(family.availability, A::Partial);
    assert!(family.limitations.contains(&L::RecorderLoss));
    assert!(!p.raw.limitations.contains(L::RecorderLoss));
    let trade = &snapshot.families[0];
    assert_eq!(
        (trade.observed, trade.lost, trade.availability),
        (64, 0, A::Authoritative)
    );
    assert!(!trade.limitations.contains(&L::RecorderLoss));
    assert!(f.state().ingress.take_losses().is_empty());
    f.finish();
    let read = |family| {
        read_observation_family(
            &f.root.join("companion"),
            &f.id,
            settings.revision(),
            settings.fingerprint(),
            family,
        )
        .unwrap()
    };
    let capture = read(F3);
    let marker = capture.incomplete.unwrap();
    assert!(
        capture.records.is_empty(),
        "incomplete capture exposed authoritative suffix"
    );
    assert_eq!((marker.lost_rows_total, marker.lineage_overflow), (3, 0));
    assert_eq!(
        marker.losses,
        facts[32..]
            .iter()
            .map(|v| ObservationLossLineage::from_observation(
                *v,
                ObservationLossCause::IngressFull
            ))
            .collect::<Vec<_>>()
    );
    let healthy = read(ObservationFamily::ExecutedTrade);
    assert!(healthy.incomplete.is_none() && healthy.losses.is_empty());
    assert_eq!(healthy.records.len(), 64);
    for (row, expected) in healthy.records.iter().zip(peers) {
        assert_eq!(row.observation, expected);
    }
    let root = ObservationRecorderSet::family_root(
        &f.root.join("companion"),
        settings.revision(),
        settings.fingerprint(),
        &f.id,
        F3,
    );
    let paths = files(&root);
    let mut rows = 0;
    let mut loss_tail = false;
    for path in paths.iter().filter(|p| {
        p.file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with(".manifest.json")
    }) {
        let m: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(m["settings_revision"], settings.revision());
        assert_eq!(m["settings_fingerprint"], settings.fingerprint());
        assert_eq!(m["family_code"], F3.code());
        assert_eq!(m["base_capture_run_id"], f.id.as_str());
        let count = m["row_count"].as_u64().unwrap();
        rows += count;
        let name = m["segment_file"].as_str().unwrap();
        assert_eq!(Path::new(name).components().count(), 1);
        let segment = paths
            .iter()
            .find(|p| p.file_name().unwrap() == name)
            .unwrap();
        let bytes = fs::read(segment).unwrap();
        assert_eq!(&bytes[..8], b"V2OBS001");
        let mut at = 8;
        let mut decoded = 0;
        while at < bytes.len() {
            let size = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            assert!((1..=16384).contains(&size));
            at += 4 + size;
            assert!(at <= bytes.len());
            decoded += 1;
        }
        assert_eq!(decoded, count);
        if !m["losses"].as_array().unwrap().is_empty() {
            let losses: Vec<ObservationLossLineage> =
                serde_json::from_value(m["losses"].clone()).unwrap();
            assert_eq!(losses, marker.losses);
            loss_tail = true;
        }
    }
    assert_eq!(rows, 32);
    assert!(loss_tail);
    f.remove();
    println!(
        "F3_RECORDING_ISOLATION=online_facts=35;stored=32;recording_drops=3;online_losses=0;peer=64;base_persisted=1;joined=true;owned_root_removed=true;semantic_replay_claim=false"
    );
}
