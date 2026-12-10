#![cfg(test)]
use super::*;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};
use v2_market_observation::continuation::{ContinuationInstanceId, ProcessingFence};
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

static NEXT: AtomicU64 = AtomicU64::new(1);
pub(super) fn fixture(rows: u32) -> (std::path::PathBuf, SharedSettingsSnapshot, CandidateScope) {
    let root = std::env::temp_dir().join(format!(
        "v2-candidate-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = rows != 0;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let scope = CandidateScope {
        capture: crate::BaseCaptureRunId::new("capture-a").unwrap(),
        fence: ProcessingFence::new(ContinuationInstanceId::new(11, 12).unwrap(), 13),
        admitted_at_us: 14,
        expected_rpi_rows: rows,
    };
    (root, settings, scope)
}

#[test]
fn real_file_prefix_matches_independent_wire_layout() {
    let (root, settings, scope) = fixture(0);
    let writer = CandidateWriter::open(&root, settings.clone(), scope).unwrap();
    let bytes = fs::read(writer.path()).unwrap();
    drop(writer);
    fs::remove_dir_all(root).unwrap();
    assert!(
        bytes.starts_with(b"V2CONT01"),
        "real candidate File is missing its versioned prefix: {} bytes",
        bytes.len()
    );
    let mut expected = b"V2CONT01".to_vec();
    expected.extend(1u32.to_le_bytes());
    expected.extend(settings.schema_version().to_le_bytes());
    for n in [
        11u64,
        12,
        13,
        14,
        settings.revision(),
        settings.fingerprint(),
    ] {
        expected.extend(n.to_le_bytes());
    }
    expected.extend([0, 0, 0, 0, 9, 0]);
    expected.extend(b"capture-a");
    assert_eq!(bytes, expected);
    assert_eq!(bytes.len(), 79);
}

#[test]
fn real_first_frame_pins_envelope_and_digest_independently() {
    use sha2::{Digest, Sha256};
    let (root, settings, scope) = fixture(0);
    let mut writer = CandidateWriter::open(&root, settings, scope).unwrap();
    writer
        .append_state(CandidateFrameKind::OpenInterestState, &[0xab, 0xcd])
        .unwrap();
    let bytes = fs::read(writer.path()).unwrap();
    drop(writer);
    fs::remove_dir_all(root).unwrap();
    let mut expected = vec![
        52, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0xab, 0xcd,
    ];
    let digest = Sha256::digest(&expected);
    expected.extend(digest);
    assert_eq!(
        &bytes[79..],
        expected,
        "real ordered frame bytes and digest must match the wire contract"
    );
    assert_eq!(expected.len(), 56);
}

pub(super) fn headers(writer: &mut CandidateWriter) {
    for kind in [
        CandidateFrameKind::OpenInterestState,
        CandidateFrameKind::ReferenceState,
        CandidateFrameKind::FamilyAdmissionState,
        CandidateFrameKind::ExecutedRpiState,
    ] {
        writer.append_state(kind, &[kind as u8 + 10]).unwrap();
    }
}

pub(super) fn complete(
    rows: u32,
) -> (
    std::path::PathBuf,
    SharedSettingsSnapshot,
    CandidateScope,
    std::path::PathBuf,
    Vec<u8>,
) {
    let (root, settings, scope) = fixture(rows);
    let mut writer = CandidateWriter::open(&root, settings.clone(), scope.clone()).unwrap();
    headers(&mut writer);
    let row = v2_market_observation::RpiContinuationRow {
        receive_time_us: 1,
        total_quantity: -0.0,
        rpi_quantity: Some(-0.0),
        missing_provider_quantity: false,
    };
    for _ in 0..rows {
        writer.append_rows(&[row]).unwrap();
    }
    writer.finish_candidate().unwrap();
    let path = writer.path().to_owned();
    drop(writer);
    let bytes = fs::read(&path).unwrap();
    (root, settings, scope, path, bytes)
}

#[test]
fn independent_end_fixture_and_zero_row_stream_retain_supplied_settings() {
    use sha2::{Digest, Sha256};
    let (root, settings, scope, path, bytes) = complete(0);
    assert_eq!(bytes.len(), 405);
    let mut expected = vec![
        102, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 6, 0, 1, 0, 0, 0, 52, 0, 0, 0,
    ];
    expected.extend(4u64.to_le_bytes());
    expected.extend(0u32.to_le_bytes());
    expected.extend(299u64.to_le_bytes());
    expected.extend(Sha256::digest(&bytes[..299]));
    let digest = Sha256::digest(&expected);
    expected.extend(digest);
    assert_eq!(&bytes[299..], expected);
    assert_eq!(expected.len(), 106);
    let checked = inspect_candidate_framing(&path, settings.clone(), &scope).unwrap();
    assert!(std::sync::Arc::ptr_eq(&checked.settings, &settings));
    assert_eq!(
        (checked.frame_count, checked.rpi_rows, checked.total_bytes),
        (4, 0, 405)
    );
    // Equal values from another supplied allocation are NOT authenticated origin.
    let equal = std::sync::Arc::new((*settings).clone());
    let checked = inspect_candidate_framing(&path, equal.clone(), &scope).unwrap();
    assert!(std::sync::Arc::ptr_eq(&checked.settings, &equal));
    assert!(!std::sync::Arc::ptr_eq(&checked.settings, &settings));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn original_row_bits_optional_presence_and_flags_survive_file_encoding() {
    use v2_market_observation::RpiContinuationRow as Row;
    let (root, settings, scope) = fixture(4);
    let mut writer = CandidateWriter::open(&root, settings.clone(), scope.clone()).unwrap();
    assert!(std::sync::Arc::ptr_eq(writer.settings(), &settings));
    headers(&mut writer);
    let rows = [
        Row {
            receive_time_us: 1,
            total_quantity: -0.0,
            rpi_quantity: Some(-0.0),
            missing_provider_quantity: true,
        },
        Row {
            receive_time_us: 2,
            total_quantity: 0.0,
            rpi_quantity: Some(0.0),
            missing_provider_quantity: false,
        },
        Row {
            receive_time_us: 3,
            total_quantity: 1.5,
            rpi_quantity: None,
            missing_provider_quantity: true,
        },
        Row {
            receive_time_us: 4,
            total_quantity: 2.5,
            rpi_quantity: None,
            missing_provider_quantity: false,
        },
    ];
    writer.append_rows(&rows[..2]).unwrap();
    writer.append_rows(&rows[2..]).unwrap();
    let summary = writer.finish_candidate().unwrap();
    assert!(writer.finish_candidate().is_err());
    assert!(writer.append_rows(&rows[..1]).is_err());
    let path = writer.path().to_owned();
    let bytes = fs::read(&path).unwrap();
    drop(writer);
    for (start, pair) in [(299usize, &rows[..2]), (417, &rows[2..])] {
        for (i, row) in pair.iter().enumerate() {
            let at = start + 22 + i * 32;
            assert_eq!(&bytes[at..at + 8], row.receive_time_us.to_le_bytes());
            assert_eq!(
                &bytes[at + 8..at + 16],
                row.total_quantity.to_bits().to_le_bytes()
            );
            assert_eq!(
                &bytes[at + 16..at + 24],
                row.rpi_quantity.map_or(0, f64::to_bits).to_le_bytes()
            );
            assert_eq!(
                bytes[at + 24],
                u8::from(row.rpi_quantity.is_some())
                    | (u8::from(row.missing_provider_quantity) << 1)
            );
        }
    }
    assert_eq!(
        inspect_candidate_framing(&path, settings, &scope).unwrap(),
        summary
    );
    fs::remove_dir_all(root).unwrap();
}

/// Independent fixture repair: do not call the production frame codec.
pub(super) fn rehash(bytes: &mut [u8]) {
    use sha2::{Digest, Sha256};
    let mut at = 79;
    while at < bytes.len() {
        let total = 4 + u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        if u16::from_le_bytes(bytes[at + 12..at + 14].try_into().unwrap()) == 6 {
            let digest = Sha256::digest(&bytes[..at]);
            bytes[at + 42..at + 74].copy_from_slice(&digest);
        }
        let digest = Sha256::digest(&bytes[at..at + total - 32]);
        bytes[at + total - 32..at + total].copy_from_slice(&digest);
        at += total;
    }
}

#[test]
fn rehashed_malformed_envelopes_orders_rows_and_end_are_rejected() {
    let (root, settings, scope, path, original) = complete(1);
    // Every mutation has freshly valid frame and whole-stream checksums.
    for (offset, value) in [
        (79 + 4, 2),
        (79 + 12, 99),
        (79 + 12, 2),
        (79 + 14, 2),
        (79 + 18, 2),
        (299 + 14, 2),
        (299 + 22 + 24, 4),
        (385 + 14, 2),
        (385 + 22, 99),
        (385 + 30, 0),
        (385 + 34, 0),
    ] {
        let mut bytes = original.clone();
        bytes[offset] = value;
        rehash(&mut bytes);
        fs::write(&path, bytes).unwrap();
        assert!(
            inspect_candidate_framing(&path, settings.clone(), &scope).is_err(),
            "accepted rehashed mutation at {offset}"
        );
    }
    let mut absent = original.clone();
    absent[299 + 22 + 24] = 0; // Absent optional value with retained negative-zero bits.
    rehash(&mut absent);
    fs::write(&path, absent).unwrap();
    assert!(inspect_candidate_framing(&path, settings, &scope).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn expected_scope_and_settings_are_compared_rather_than_adopted() {
    let (root, settings, scope, path, original) = complete(1);
    for offset in [0usize, 8, 12, 16, 24, 32, 40, 48, 56, 64, 68, 70] {
        let mut bytes = original.clone();
        bytes[offset] ^= 1;
        rehash(&mut bytes);
        fs::write(&path, bytes).unwrap();
        assert!(
            inspect_candidate_framing(&path, settings.clone(), &scope).is_err(),
            "identity byte {offset}"
        );
    }
    fs::write(&path, &original).unwrap();
    let mut wrong = scope.clone();
    wrong.admitted_at_us += 1;
    assert!(inspect_candidate_framing(&path, settings.clone(), &wrong).is_err());
    let mut candidate = settings.candidate().clone();
    candidate.leverage += 1.0;
    let other = SettingsPort::new().apply(candidate).unwrap();
    assert!(inspect_candidate_framing(&path, other, &scope).is_err());
    for length in [0, 7, 69, 78, 79, 80, 298, 299, original.len() - 1] {
        fs::write(&path, &original[..length]).unwrap();
        assert!(inspect_candidate_framing(&path, settings.clone(), &scope).is_err());
    }
    for tail in [vec![0], original[original.len() - 106..].to_vec()] {
        let mut bytes = original.clone();
        bytes.extend(tail);
        fs::write(&path, bytes).unwrap();
        assert!(inspect_candidate_framing(&path, settings.clone(), &scope).is_err());
    }
    fs::remove_dir_all(root).unwrap();
}
