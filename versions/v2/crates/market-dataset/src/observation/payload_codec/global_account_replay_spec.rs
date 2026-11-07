use super::*;
use crate::{
    AsyncDatasetRecorder, BaseCaptureRunId, CausalReplayItem, DatasetRecord, ObservationAdmission,
    ObservationRecorderSet, read_observation_family, replay_with_observations,
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use v2_market_observation::*;
use v2_runtime_core::{EvidenceSnapshot, SettingsCandidate, SettingsPort};

static NEXT: AtomicU64 = AtomicU64::new(1);
struct Root(PathBuf);
impl Root {
    fn claim() -> Self {
        for _ in 0..16 {
            let path = std::env::temp_dir().join(format!(
                "v2-f1-raw-order-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot claim fixture root: {e}"),
            }
        }
        panic!("fixture root collision limit");
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn request(settings: &v2_runtime_core::SharedSettingsSnapshot, ordinal: u64) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::GlobalAccountRatio,
        IdentityProvenance::PayloadVerified,
        3,
        settings.revision(),
        settings.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::GlobalAccountRatio,
            ProviderSampleIdentity::new(source, 0, 1_000_000, 3_000_000).unwrap(),
            [],
        ),
        ObservationPayload::GlobalAccountRatioDetails(GlobalAccountRatioDetails {
            long_short_ratio: 2.5,
            long_account_fraction: 0.2,
            short_account_fraction: 0.4,
            period_us: 300_000_000,
            period_end_us: 1_000_000,
            request_started_us: 2_000_000,
            request_sequence: ordinal,
        }),
    )
}
fn ordinal(value: &crate::ObservationRecord) -> u64 {
    let ObservationPayload::GlobalAccountRatioDetails(v) = value.observation.payload else {
        panic!("global record");
    };
    v.request_sequence
}

#[test]
fn reverse_equal_time_requests_survive_standalone_reader_and_actual_causal_replay() {
    let root = Root::claim();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.global_account_ratio_sampler = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.sampled_queue_capacity = 4;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let base_root = root.0.join("base");
    let mut base = AsyncDatasetRecorder::start(settings.clone(), base_root.clone()).unwrap();
    let id = BaseCaptureRunId::new(base.status().capture_run_id).unwrap();
    base.try_record(DatasetRecord::from_evidence(
        &EvidenceSnapshot::unavailable(),
    ));
    base.sender.take();
    base.worker
        .take()
        .unwrap()
        .join()
        .expect("actual base worker join");
    drop(base);
    let observation_root = root.0.join("observations");
    let recorder =
        ObservationRecorderSet::start(observation_root.clone(), settings.clone(), id.clone(), 8, 4)
            .unwrap();
    for n in [8, 7] {
        assert_eq!(
            recorder.try_record(request(&settings, n), settings.clone()),
            ObservationAdmission::Accepted
        );
    }
    recorder.close().expect("actual companion workers joined");
    let capture = read_observation_family(
        &observation_root,
        &id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::GlobalAccountRatio,
    )
    .unwrap();
    assert_eq!(
        capture.records.iter().map(ordinal).collect::<Vec<_>>(),
        vec![7, 8]
    );
    assert!(
        capture
            .records
            .iter()
            .all(|v| v.observation.header.sample.provider_sequence == 0)
    );
    let replay = replay_with_observations(
        &base_root.join(id.as_str()),
        &observation_root,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    let values = replay
        .items
        .iter()
        .filter_map(|v| match v {
            CausalReplayItem::Observation(row) => Some(ordinal(row)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(values, vec![7, 8]);
    assert_eq!((replay.base_records, replay.observation_records), (1, 2));
    assert!(replay.reference_snapshot.is_none());
    assert!(replay.open_interest_snapshot.is_none());
}
