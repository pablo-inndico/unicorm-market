use std::{fs, sync::atomic::Ordering};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

use super::metadata::{
    commit_causal_dispositions, commit_causal_losses, snapshot_causal_dispositions,
    snapshot_causal_losses,
};
use crate::observation::{
    BaseCaptureRunId, HistoricalOpenInterestDisposition, HistoricalOpenInterestDispositionKind,
    ObservationLossLineage, RecorderStatus, incomplete,
};

#[test]
fn metadata_snapshot_is_not_removed_before_the_durable_commit_boundary() {
    let status = RecorderStatus::new(4, 4, 4096, true);
    assert!(status.push_loss(ObservationLossLineage::legacy(1, 2, 3, 4)));
    let disposition = HistoricalOpenInterestDisposition {
        schema_version: 1,
        kind_code: 1,
        pair: "BTCUSDT".to_owned(),
        period: "5m".to_owned(),
        period_end_us: 3,
        open_interest_bits: 1,
        provider_value_bits: 2,
        source_generation: 1,
        request_sequence: 2,
        source_revision: 7,
        source_fingerprint: 9,
        receive_time_us: 4,
    };
    status.shadow_disposition(
        &disposition,
        HistoricalOpenInterestDispositionKind::ExactDuplicate,
    );
    status
        .historical_dispositions
        .lock()
        .unwrap()
        .push_back(disposition);
    status.lineage_overflow.store(2, Ordering::Release);

    let (losses, loss_len) = snapshot_causal_losses(&status, 4, false).unwrap();
    let (dispositions, disposition_len) = snapshot_causal_dispositions(&status, 4, false).unwrap();
    assert_eq!(status.losses.lock().unwrap().len(), 1);
    assert_eq!(status.historical_dispositions.lock().unwrap().len(), 1);
    assert_eq!(status.lineage_overflow.load(Ordering::Acquire), 2);

    commit_causal_losses(&status, loss_len, 4, false, losses.len()).unwrap();
    commit_causal_dispositions(&status, disposition_len, 4, false, dispositions.len()).unwrap();
    assert!(status.losses.lock().unwrap().is_empty());
    assert!(status.historical_dispositions.lock().unwrap().is_empty());
    let (shadow_losses, shadow_loss_overflow) = status.full_capture_lineage().unwrap();
    let (shadow_dispositions, shadow_disposition_overflow) =
        status.full_capture_dispositions().unwrap();
    assert_eq!(shadow_losses.len(), 1);
    assert_eq!(shadow_loss_overflow, 0);
    assert_eq!(shadow_dispositions.len(), 1);
    assert_eq!(shadow_disposition_overflow, [0; 4]);

    let root = std::env::temp_dir().join(format!("v2-full-capture-shadow-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let base = BaseCaptureRunId::new("full-shadow-capture").unwrap();
    incomplete::write_terminal_failed(
        &root,
        &settings,
        &base,
        ObservationFamily::HistoricalOpenInterest,
        &status,
    )
    .unwrap();
    let marker = incomplete::validate_marker(
        &root.join(incomplete::INCOMPLETE_MARKER),
        &base,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    assert_eq!(marker.losses.len(), 1);
    assert_eq!(marker.dispositions.len(), 1);
    assert_eq!(marker.lost_rows_total, 1);
    fs::remove_dir_all(root).unwrap();
}
