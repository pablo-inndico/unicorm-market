//! Focused actual-owner isolation from a genuinely blocked F1 recorder worker.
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
use v2_market_observation::{LimitationCode as L, TradeSide, TypedObservation};
const F1: ObservationFamily = ObservationFamily::GlobalAccountRatio;
#[path = "positioning_recording_isolation_fixture.rs"]
mod fixture;
use fixture::{Fixture, files};
#[test]
#[ignore = "owned native F1 blocked worker/file proof; exact resource admission"]
fn blocked_f1_recording_keeps_actual_owner_and_trade_publication_authoritative() {
    let mut f = Fixture::new();
    let settings = f.state().settings.clone();
    let end = crate::now_us() - 1000;
    let mut facts = Vec::with_capacity(3);
    for (n, period, ratio) in [(1, end - 300_000_000, 1.0), (2, end, 4.0), (3, end, 5.0)] {
        let mut v = observation(&settings, false);
        v.header.sample.event_time_us = period;
        v.header.sample.receive_time_us = end + n * 10;
        let ObservationPayload::GlobalAccountRatioDetails(ref mut d) = v.payload else {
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
    f.process(peer, true);
    let r = f.recorder.as_ref().unwrap();
    assert_eq!(
        (
            r.status(F1).depth,
            r.status(F1).high_water,
            r.status(F1).drops,
            r.status(F1).records
        ),
        (1, 1, 2, 0)
    );
    f.state().publish();
    let snapshot = f.state().cache.try_snapshot().unwrap();
    let raw = snapshot.global_account.unwrap();
    let change = snapshot.global_account_change.unwrap();
    assert_eq!(
        (raw.availability, change.availability),
        (A::Authoritative, A::Authoritative)
    );
    assert_eq!(
        (
            raw.reported_receipts,
            raw.distinct_periods,
            change.series.value
        ),
        (3, 2, Some(4.0))
    );
    assert_eq!(change.series.current.unwrap().fact, raw.latest.unwrap());
    let family = &snapshot.families[usize::from(F1.code() - 1)];
    assert_eq!(
        (
            family.observed,
            family.lost,
            family.telemetry.recorder_drops
        ),
        (3, 0, 2)
    );
    assert_eq!(family.availability, A::Partial);
    assert!(family.limitations.contains(&L::RecorderLoss));
    assert!(!raw.limitations.contains(L::RecorderLoss));
    let peer_index = usize::from(ObservationFamily::ExecutedTrade.code() - 1);
    assert_eq!(
        (
            snapshot.families[peer_index].observed,
            snapshot.families[peer_index].lost
        ),
        (1, 0)
    );
    assert_eq!(snapshot.families[peer_index].availability, A::Authoritative);
    assert!(
        !snapshot.families[peer_index]
            .limitations
            .contains(&L::RecorderLoss)
    );
    assert!(f.state().ingress.take_losses().is_empty());
    f.finish();
    let read = |family| {
        read_observation_family(
            &f.root,
            &f.id,
            settings.revision(),
            settings.fingerprint(),
            family,
        )
        .unwrap()
    };
    let capture = read(F1);
    let marker = capture.incomplete.unwrap();
    assert_eq!(marker.lost_rows_total, 2);
    assert_eq!(marker.lineage_overflow, 0);
    assert_eq!(
        marker.losses,
        facts[1..]
            .iter()
            .map(|v| ObservationLossLineage::from_observation(
                *v,
                ObservationLossCause::IngressFull
            ))
            .collect::<Vec<_>>()
    );
    let trades = read(ObservationFamily::ExecutedTrade);
    assert!(trades.incomplete.is_none());
    assert_eq!(trades.records.len(), 1);
    assert_eq!(trades.records[0].observation, peer);
    let family_root = ObservationRecorderSet::family_root(
        &f.root,
        settings.revision(),
        settings.fingerprint(),
        &f.id,
        F1,
    );
    let paths = files(&family_root);
    let mut manifests: Vec<serde_json::Value> = paths
        .iter()
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with(".manifest.json")
        })
        .map(|p| serde_json::from_slice(&fs::read(p).unwrap()).unwrap())
        .collect();
    manifests.sort_by_key(|m| m["segment_id"].as_u64().unwrap());
    assert_eq!(manifests.len(), 2);
    for (index, manifest) in manifests.iter().enumerate() {
        assert_eq!(manifest["row_count"], usize::from(index == 0));
        assert_eq!(manifest["settings_revision"], settings.revision());
        assert_eq!(manifest["settings_fingerprint"], settings.fingerprint());
        assert_eq!(manifest["family_code"], F1.code());
        assert_eq!(manifest["base_capture_run_id"], f.id.as_str());
        let name = manifest["segment_file"].as_str().unwrap();
        assert_eq!(Path::new(name).components().count(), 1);
        let segment = paths
            .iter()
            .find(|p| p.file_name().unwrap() == name)
            .unwrap();
        let bytes = fs::read(segment).unwrap();
        assert!(bytes.len() >= 8);
        assert_eq!(&bytes[..8], b"V2OBS001");
        if index == 0 {
            assert!(bytes.len() >= 12);
            let size = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
            assert!((1..=16384).contains(&size));
            assert_eq!(bytes.len(), 12 + size, "exactly one framed row");
            assert_eq!(manifest["losses"], serde_json::json!([]));
        } else {
            assert_eq!(bytes.len(), 8, "metadata-only causal loss tail");
            let losses: Vec<ObservationLossLineage> =
                serde_json::from_value(manifest["losses"].clone()).unwrap();
            assert_eq!(losses, marker.losses);
        }
        let checksum = manifest["checksum_sha256"].as_str().unwrap();
        assert!(checksum.len() == 64 && checksum.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    f.remove();
    println!(
        "F1_RECORDING_ISOLATION=online_facts=3;recorded_f1=1;recording_drops=2;online_losses=0;peer=1;joined=true;owned_root_removed=true;raw_f1_checksum_independently_verified=false"
    );
}
