use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use v2_market_observation::{
    ObservationFamily,
    continuation::{CoveragePrecision, HistoryCoverage},
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
static NEXT_ANCHOR: AtomicU64 = AtomicU64::new(1);

fn anchor() -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "v2-archive-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT_ANCHOR.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&path).unwrap();
    fs::File::open(path.parent().unwrap())
        .unwrap()
        .sync_all()
        .unwrap();
    path
}
fn record() -> ArchiveOmissionRecord {
    ArchiveOmissionRecord {
        family: ObservationFamily::CurrentOpenInterest,
        original: None,
        kind: ArchiveOmissionKind::OperationalQuality,
        reason: ArchiveOmissionReason::NoOwner,
        omitted_rows: 0,
        omitted_transitions: 0,
        observed_at_us: 100,
    }
}
fn summary() -> ArchiveCohortSummary {
    ArchiveCohortSummary {
        attempted_records: 1,
        accepted_details: 1,
        unavailable_details: 0,
        attempt_precision: CoveragePrecision::Exact,
        omissions: HistoryCoverage::new(),
        closed_at_us: 200,
    }
}

#[test]
fn real_file_prefix_commit_is_required_before_an_ack_can_be_verified() {
    let anchor = anchor();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let scope = ArchiveScopeId::new(7, 1).unwrap();
    let mut writer = ArchivePrefixWriter::open(&anchor, settings.clone(), scope, 1, None).unwrap();
    assert!(Arc::ptr_eq(writer.settings_snapshot(), &settings));
    assert!(writer.acknowledgement().is_none());
    writer.append(1, record()).unwrap();
    let ack = writer
        .commit(summary())
        .expect("real prefix must publish and sync its data and manifest");
    let verified = verify_archive_prefix(&anchor, settings.clone(), ack.reference()).unwrap();
    assert!(Arc::ptr_eq(verified.settings_snapshot(), &settings));
    assert_eq!(verified.cohort_summary(), summary());
    assert_eq!(verified.reference(), ack.reference());
}

#[test]
fn accepted_consumed_and_durable_positions_cannot_be_substituted() {
    let root = anchor();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let scope = ArchiveScopeId::new(8, 1).unwrap();
    let mut writer = ArchivePrefixWriter::open(&root, settings.clone(), scope, 1, None).unwrap();
    assert!(writer.commit(summary()).is_err()); // accepted1, consumed0
    assert!(writer.acknowledgement().is_none());
    writer.append(1, record()).unwrap();
    assert!(writer.append(1, record()).is_err());
    assert!(writer.append(3, record()).is_err());
    let ack = writer.commit(summary()).unwrap();
    assert_eq!(
        writer.commit(summary()).unwrap().reference(),
        ack.reference()
    );
    let mut conflicting = summary();
    conflicting.closed_at_us += 1;
    assert!(writer.commit(conflicting).is_err());
    assert!(writer.append(2, record()).is_err());
    assert!(
        verify_archive_prefix(
            &root,
            settings,
            ArchivePrefixReference::new(scope, 1, [0; 32]).unwrap()
        )
        .is_err()
    );
}

#[test]
fn every_commit_failpoint_or_unwind_withholds_ack_and_retains_exact_retry() {
    use super::publication::Point;
    for point in [
        Point::DataSynced,
        Point::DataPublished,
        Point::DataDirectorySynced,
        Point::ManifestSynced,
        Point::ManifestPublished,
        Point::FinalDirectorySynced,
    ] {
        for panic in [false, true] {
            let root = anchor();
            let settings = SettingsPort::new()
                .apply(SettingsCandidate::minimal("BTCUSDT"))
                .unwrap();
            let mut writer = ArchivePrefixWriter::open(
                &root,
                settings.clone(),
                ArchiveScopeId::new(9, 1).unwrap(),
                1,
                None,
            )
            .unwrap();
            writer.append(1, record()).unwrap();
            let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                writer.commit_observed(summary(), &mut |observed| {
                    if observed == point {
                        if panic {
                            panic!("controlled archive commit unwind");
                        }
                        return Err("injected archive commit failure".into());
                    }
                    Ok(())
                })
            }));
            assert!(if panic {
                interrupted.is_err()
            } else {
                interrupted.unwrap().is_err()
            });
            assert!(
                writer.acknowledgement().is_none(),
                "false ACK after {point:?}"
            );
            assert!(writer.append(2, record()).is_err());
            let ack = writer.commit(summary()).unwrap();
            assert_eq!(
                verify_archive_prefix(&root, settings, ack.reference())
                    .unwrap()
                    .cohort_summary(),
                summary()
            );
        }
    }
}

#[test]
fn hierarchy_parent_sync_is_required_even_after_an_earlier_mkdir_succeeded() {
    use super::publication::Point;
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    for index in 0..4 {
        for fail in [Point::DirectoryReady(index), Point::DirectorySynced(index)] {
            let root = anchor();
            let scope = ArchiveScopeId::new(10, 1).unwrap();
            assert!(
                ArchivePrefixWriter::open_observed(
                    &root,
                    settings.clone(),
                    scope,
                    1,
                    None,
                    &mut |point| {
                        if point == fail {
                            Err("injected hierarchy failure".into())
                        } else {
                            Ok(())
                        }
                    }
                )
                .is_err()
            );
            let mut seen = Vec::new();
            let mut writer = ArchivePrefixWriter::open_observed(
                &root,
                settings.clone(),
                scope,
                1,
                None,
                &mut |point| {
                    seen.push(point);
                    Ok(())
                },
            )
            .unwrap();
            for i in 0..4 {
                assert!(seen.contains(&Point::DirectorySynced(i)));
            }
            writer.append(1, record()).unwrap();
            writer.commit(summary()).unwrap();
        }
    }
    assert!(
        ArchivePrefixWriter::open(
            &anchor().join("missing-anchor"),
            settings,
            ArchiveScopeId::new(11, 1).unwrap(),
            1,
            None
        )
        .is_err()
    );
}

#[test]
fn an_empty_live_lease_cannot_be_reclassified_as_an_abandoned_writer() {
    use super::publication::Point;
    use std::{sync::mpsc, thread, time::Duration};
    let root = anchor();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let scope = ArchiveScopeId::new(12, 1).unwrap();
    let (entered, ready) = mpsc::sync_channel(1);
    let (resume, release) = mpsc::sync_channel(1);
    let worker_root = root.clone();
    let worker_settings = settings.clone();
    let worker = thread::spawn(move || {
        ArchivePrefixWriter::open_observed(
            &worker_root,
            worker_settings,
            scope,
            1,
            None,
            &mut |point| {
                if point == Point::LeaseCreated {
                    let _ = entered.send(());
                    release
                        .recv_timeout(Duration::from_secs(5))
                        .map_err(|e| e.to_string())?;
                }
                Ok(())
            },
        )
    });
    let reached = ready.recv_timeout(Duration::from_secs(2));
    let refused = if reached.is_ok() {
        ArchivePrefixWriter::open(&root, settings, scope, 1, None).is_err()
    } else {
        false
    };
    let _ = resume.send(());
    let first = worker.join().unwrap();
    assert!(reached.is_ok());
    assert!(refused);
    assert!(first.is_ok());
}

#[test]
fn append_failure_is_sticky_and_conflicting_final_bytes_are_never_overwritten() {
    let root = anchor();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let scope = ArchiveScopeId::new(13, 1).unwrap();
    let mut failed = ArchivePrefixWriter::open(&root, settings.clone(), scope, 1, None).unwrap();
    failed.set_data_writable_for_test(false);
    assert!(failed.append(1, record()).is_err());
    failed.set_data_writable_for_test(true);
    assert!(failed.append(1, record()).is_err());
    let mut empty = summary();
    empty.attempted_records = 0;
    empty.accepted_details = 0;
    assert!(failed.commit(empty).is_err()); // no certificate even for count0
    let scope = ArchiveScopeId::new(13, 2).unwrap();
    let mut writer = ArchivePrefixWriter::open(&root, settings.clone(), scope, 1, None).unwrap();
    writer.append(1, record()).unwrap();
    let data = super::publication::prefix_path(&root, &settings, scope, 1).join("loss.data");
    fs::write(&data, b"unrelated immutable bytes").unwrap();
    assert!(writer.commit(summary()).is_err());
    assert_eq!(fs::read(&data).unwrap(), b"unrelated immutable bytes");
    assert!(writer.acknowledgement().is_none());
}

#[test]
fn successive_cohorts_keep_exact_disjoint_totals_and_reject_predecessor_substitution() {
    let root = anchor();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let scope = ArchiveScopeId::new(14, 1).unwrap();
    let mut first = ArchivePrefixWriter::open(&root, settings.clone(), scope, 1, None).unwrap();
    first.append(1, record()).unwrap();
    let mut lost = summary();
    lost.attempted_records = 3;
    lost.unavailable_details = 2;
    lost.omissions = HistoryCoverage::from_counts(2, 0, CoveragePrecision::Exact);
    let ack = first.commit(lost).unwrap();
    assert_eq!(ack.cumulative_summary().omissions.omitted_rows(), 2);
    let mut second =
        ArchivePrefixWriter::open(&root, settings.clone(), scope, 2, Some(ack.clone())).unwrap();
    second.append(1, record()).unwrap();
    lost.closed_at_us += 1;
    let next = second.commit(lost).unwrap();
    assert_eq!(next.cumulative_summary().attempted_records, 6);
    assert_eq!(next.cumulative_summary().omissions.omitted_rows(), 4);
    assert_eq!(
        next.cumulative_summary().omissions.precision(),
        CoveragePrecision::Exact
    );
    verify_archive_prefix(&root, settings.clone(), next.reference()).unwrap();
    assert!(
        ArchivePrefixWriter::open(
            &root,
            settings.clone(),
            ArchiveScopeId::new(14, 2).unwrap(),
            3,
            Some(next.clone())
        )
        .is_err()
    );
    let other_settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    assert!(
        ArchivePrefixWriter::open(&root, other_settings, scope, 3, Some(next.clone())).is_err()
    );
    let data = super::publication::prefix_path(&root, &settings, scope, 1).join("loss.data");
    fs::write(data, b"corrupted prior cohort").unwrap();
    assert!(verify_archive_prefix(&root, settings, next.reference()).is_err());
}

#[test]
fn byte_bounds_and_closed_codec_values_fail_without_growing_a_prefix_buffer() {
    let root = anchor();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut writer = ArchivePrefixWriter::open(
        &root,
        settings.clone(),
        ArchiveScopeId::new(15, 1).unwrap(),
        1,
        None,
    )
    .unwrap();
    writer.set_byte_count_for_test(super::MAX_BYTES);
    assert!(writer.append(1, record()).is_err());
    let bytes = super::record::encode(1, record(), &settings).unwrap();
    for offset in [8, 10, 11, 36] {
        let mut bad = bytes.clone();
        bad[offset] = 255;
        assert!(super::record::decode(&bad, &settings).is_err());
    }
    assert!(super::record::decode(&vec![0; super::MAX_FRAME + 1], &settings).is_err());
    assert!(super::record::decode(&bytes[..bytes.len() - 1], &settings).is_err());
}

#[test]
fn original_source_identity_is_preserved_and_cross_settings_requires_an_explicit_reason() {
    use v2_market_observation::{
        IdentityProvenance, MarketFamily, PairIdentity, ProviderSampleIdentity, SourceIdentity,
        SourceRoute, VenueId,
    };
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let identity = ProviderSampleIdentity {
        source: SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::CurrentOpenInterest,
            IdentityProvenance::RouteConfigured,
            1,
            settings.revision(),
            settings.fingerprint(),
        ),
        provider_sequence: 3,
        event_time_us: 80,
        receive_time_us: 90,
    };
    let mut row = record();
    row.kind = ArchiveOmissionKind::ProviderRows;
    row.reason = ArchiveOmissionReason::NoRecorder;
    row.original = Some(identity);
    row.omitted_rows = 1;
    row.omitted_transitions = 1;
    let bytes = super::record::encode(1, row, &settings).unwrap();
    assert_eq!(super::record::decode(&bytes, &settings).unwrap(), (1, row));
    row.original.as_mut().unwrap().source.settings_revision += 1;
    assert!(super::record::encode(1, row, &settings).is_err());
    row.reason = ArchiveOmissionReason::StaleSourceSettings;
    let bytes = super::record::encode(1, row, &settings).unwrap();
    assert_eq!(
        super::record::decode(&bytes, &settings).unwrap().1.original,
        row.original
    );
    row.reason = ArchiveOmissionReason::RecordingDisabled;
    assert!(super::record::encode(1, row, &settings).is_err());
}

#[test]
fn disjoint_cumulative_counter_overflow_remains_a_lower_bound_not_a_wrapped_exact_count() {
    let root = anchor();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let scope = ArchiveScopeId::new(16, 1).unwrap();
    let mut first = ArchivePrefixWriter::open(&root, settings.clone(), scope, 1, None).unwrap();
    first.append(1, record()).unwrap();
    let mut large = summary();
    large.attempted_records = u64::MAX;
    large.unavailable_details = u64::MAX - 1;
    large.omissions = HistoryCoverage::from_counts(u64::MAX, 0, CoveragePrecision::Exact);
    let previous = first.commit(large).unwrap();
    let mut second =
        ArchivePrefixWriter::open(&root, settings.clone(), scope, 2, Some(previous)).unwrap();
    second.append(1, record()).unwrap();
    large.closed_at_us += 1;
    let ack = second.commit(large).unwrap();
    assert_eq!(ack.cumulative_summary().attempted_records, u64::MAX);
    assert_eq!(
        ack.cumulative_summary().attempt_precision,
        CoveragePrecision::LowerBound
    );
    assert_eq!(
        ack.cumulative_summary().omissions.precision(),
        CoveragePrecision::LowerBound
    );
    verify_archive_prefix(&root, settings, ack.reference()).unwrap();
}

#[test]
fn expected_manifest_hash_cannot_bypass_schema_identity_or_counter_validation() {
    use sha2::{Digest, Sha256};
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let scope = ArchiveScopeId::new(17, 1).unwrap();
    for (key, value) in [
        ("schema_version", serde_json::json!(2)),
        ("complete", serde_json::json!(false)),
        ("scope_epoch", serde_json::json!(2)),
        ("unexpected", serde_json::json!(1)),
    ] {
        let root = anchor();
        let mut writer =
            ArchivePrefixWriter::open(&root, settings.clone(), scope, 1, None).unwrap();
        writer.append(1, record()).unwrap();
        writer.commit(summary()).unwrap();
        let path = super::publication::prefix_path(&root, &settings, scope, 1).join("PREFIX.json");
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        json[key] = value;
        let bytes = serde_json::to_vec(&json).unwrap();
        fs::write(&path, &bytes).unwrap();
        let reference =
            ArchivePrefixReference::new(scope, 1, Sha256::digest(&bytes).into()).unwrap();
        assert!(
            verify_archive_prefix(&root, settings.clone(), reference).is_err(),
            "accepted {key}"
        );
    }
    let root = anchor();
    let mut writer = ArchivePrefixWriter::open(&root, settings.clone(), scope, 1, None).unwrap();
    writer.append(1, record()).unwrap();
    writer.commit(summary()).unwrap();
    let path = super::publication::prefix_path(&root, &settings, scope, 1).join("PREFIX.json");
    let bytes = vec![b' '; super::MAX_FRAME + 1];
    fs::write(path, &bytes).unwrap();
    assert!(
        verify_archive_prefix(
            &root,
            settings,
            ArchivePrefixReference::new(scope, 1, Sha256::digest(&bytes).into()).unwrap()
        )
        .is_err()
    );
}

#[test]
fn valid_checksums_cannot_certify_an_oversized_or_truncated_data_frame() {
    use sha2::{Digest, Sha256};
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let scope = ArchiveScopeId::new(18, 1).unwrap();
    for truncated in [false, true] {
        let root = anchor();
        let mut writer =
            ArchivePrefixWriter::open(&root, settings.clone(), scope, 1, None).unwrap();
        writer.append(1, record()).unwrap();
        writer.commit(summary()).unwrap();
        let path = super::publication::prefix_path(&root, &settings, scope, 1);
        let mut data = fs::read(path.join("loss.data")).unwrap();
        if truncated {
            data.truncate(50);
        } else {
            data[48..52].copy_from_slice(&((super::MAX_FRAME + 1) as u32).to_le_bytes());
        }
        fs::write(path.join("loss.data"), &data).unwrap();
        let mut m: serde_json::Value =
            serde_json::from_slice(&fs::read(path.join("PREFIX.json")).unwrap()).unwrap();
        m["data_bytes"] = serde_json::json!(data.len());
        m["data_sha256"] = serde_json::json!(super::manifest::hex(Sha256::digest(&data).into()));
        let bytes = serde_json::to_vec(&m).unwrap();
        fs::write(path.join("PREFIX.json"), &bytes).unwrap();
        let reference =
            ArchivePrefixReference::new(scope, 1, Sha256::digest(&bytes).into()).unwrap();
        assert!(verify_archive_prefix(&root, settings.clone(), reference).is_err());
    }
}

#[test]
fn a_predecessor_from_another_anchor_cannot_certify_an_incomplete_destination_chain() {
    let source = anchor();
    let destination = anchor();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let scope = ArchiveScopeId::new(19, 1).unwrap();
    let mut first = ArchivePrefixWriter::open(&source, settings.clone(), scope, 1, None).unwrap();
    first.append(1, record()).unwrap();
    let previous = first.commit(summary()).unwrap();
    assert!(ArchivePrefixWriter::open(&destination, settings, scope, 2, Some(previous)).is_err());
}

fn identified_provider(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
) -> ArchiveOmissionRecord {
    use v2_market_observation::{
        IdentityProvenance, MarketFamily, PairIdentity, ProviderSampleIdentity, SourceIdentity,
        SourceRoute, VenueId,
    };
    let mut row = record();
    row.kind = ArchiveOmissionKind::ProviderRows;
    row.reason = ArchiveOmissionReason::NoRecorder;
    row.omitted_rows = 1;
    row.original = Some(
        ProviderSampleIdentity::new(
            SourceIdentity::new(
                VenueId::Binance,
                MarketFamily::UsdM,
                PairIdentity::new("BTCUSDT").unwrap(),
                SourceRoute::CurrentOpenInterest,
                IdentityProvenance::RouteConfigured,
                1,
                settings.revision(),
                settings.fingerprint(),
            ),
            0,
            80,
            90,
        )
        .unwrap(),
    );
    row
}

#[test]
fn zero_sequence_permitted_by_the_existing_sample_contract_is_not_discarded() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let row = identified_provider(&settings);
    let encoded = super::record::encode(1, row, &settings)
        .expect("shared sample identity permits sequence zero");
    assert_eq!(super::record::decode(&encoded, &settings).unwrap().1, row);
}

#[test]
fn noncausal_original_identity_cannot_enter_encode_or_decode() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut row = identified_provider(&settings);
    row.original.as_mut().unwrap().provider_sequence = 1;
    let mut encoded = super::record::encode(1, row, &settings).unwrap();
    row.original.as_mut().unwrap().event_time_us = 91;
    assert!(super::record::encode(1, row, &settings).is_err());
    let event_offset = encoded.len() - 16;
    encoded[event_offset..event_offset + 8].copy_from_slice(&91_u64.to_le_bytes());
    assert!(super::record::decode(&encoded, &settings).is_err());
}

#[test]
fn failure_or_panic_after_real_append_bytes_cannot_certify_the_old_record_count() {
    use super::publication::{Point, prefix_path};
    for panic in [false, true] {
        let root = anchor();
        let settings = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let scope = ArchiveScopeId::new(20, 1).unwrap();
        let mut writer =
            ArchivePrefixWriter::open(&root, settings.clone(), scope, 1, None).unwrap();
        let data = prefix_path(&root, &settings, scope, 1).join("loss.partial");
        let before = fs::metadata(&data).unwrap().len();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            writer.append_observed(1, record(), &mut |point| {
                if point == Point::AppendLengthWritten {
                    if panic {
                        panic!("controlled partial append unwind");
                    }
                    return Err("injected failure after actual frame bytes".into());
                }
                Ok(())
            })
        }));
        assert!(if panic {
            outcome.is_err()
        } else {
            outcome.unwrap().is_err()
        });
        assert!(
            fs::metadata(data).unwrap().len() > before,
            "fixture did not actually write a partial frame"
        );
        let mut empty = summary();
        empty.attempted_records = 0;
        empty.accepted_details = 0;
        assert!(writer.commit(empty).is_err());
        assert!(writer.append(1, record()).is_err());
        assert!(writer.acknowledgement().is_none());
    }
}
