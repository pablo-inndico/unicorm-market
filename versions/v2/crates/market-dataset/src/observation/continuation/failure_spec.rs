use super::*;
use std::fs;

#[test]
fn real_read_only_handle_failure_is_sticky() {
    let (root, settings, scope) = super::spec::fixture(0);
    let mut writer = CandidateWriter::open(&root, settings, scope).unwrap();
    let path = writer.path().to_owned();
    let original = writer.replace_file_for_test(fs::File::open(&path).unwrap());
    assert!(
        writer
            .append_state(CandidateFrameKind::OpenInterestState, &[1])
            .is_err()
    );
    drop(writer.replace_file_for_test(original));
    assert!(
        writer
            .append_state(CandidateFrameKind::OpenInterestState, &[1])
            .is_err()
    );
    assert!(writer.finish_candidate().is_err());
    drop(writer);
    assert_eq!(fs::read(&path).unwrap().len(), 79);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn global_byte_budget_is_checked_before_payload_copy() {
    let (root, settings, scope) = super::spec::fixture(0);
    let mut writer = CandidateWriter::open(&root, settings, scope).unwrap();
    writer
        .append_state(CandidateFrameKind::OpenInterestState, &[7])
        .unwrap();
    writer.set_bytes_for_test(MAX_BYTES - 106);
    assert!(
        writer
            .append_state(CandidateFrameKind::ReferenceState, &[9])
            .is_err()
    );
    let retained = writer.first_payload_byte_for_test();
    drop(writer);
    fs::remove_dir_all(root).unwrap();
    assert_eq!(
        retained, 7,
        "byte-budget rejection copied the next payload before preflight"
    );
}

#[test]
fn exact_frame_and_row_bounds_and_one_shot_completion() {
    use v2_market_observation::RpiContinuationRow;
    let (root, settings, scope) = super::spec::fixture(510);
    let mut writer = CandidateWriter::open(&root, settings.clone(), scope.clone()).unwrap();
    writer
        .append_state(CandidateFrameKind::OpenInterestState, &[7; 16330])
        .unwrap();
    assert_eq!(fs::metadata(writer.path()).unwrap().len(), 79 + 16384);
    for kind in [
        CandidateFrameKind::ReferenceState,
        CandidateFrameKind::FamilyAdmissionState,
        CandidateFrameKind::ExecutedRpiState,
    ] {
        writer.append_state(kind, &[1]).unwrap();
    }
    let row = RpiContinuationRow {
        receive_time_us: 1,
        total_quantity: 1.0,
        rpi_quantity: None,
        missing_provider_quantity: true,
    };
    writer.append_rows(&[row; 510]).unwrap();
    let summary = writer.finish_candidate().unwrap();
    let path = writer.path().to_owned();
    assert!(writer.finish_candidate().is_err());
    drop(writer);
    assert_eq!(
        inspect_candidate_framing(&path, settings, &scope).unwrap(),
        summary
    );
    assert!(std::mem::size_of::<CandidateWriter>() < 20 * 1024);
    // Structural inline bytes only: excludes Settings/path heaps, kernel I/O,
    // allocator state, actual exporter prefix/queues/stacks and process RSS.
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn preflight_rejections_are_sticky_and_do_not_write() {
    for case in 0..6 {
        let (root, settings, scope) = super::spec::fixture(1);
        let mut writer = CandidateWriter::open(&root, settings, scope).unwrap();
        if case >= 2 {
            super::spec::headers(&mut writer);
        }
        let before = fs::read(writer.path()).unwrap();
        let result = match case {
            0 => writer.append_state(CandidateFrameKind::ReferenceState, &[1]),
            1 => writer.append_state(CandidateFrameKind::OpenInterestState, &[1; 16331]),
            2 => writer.append_rows(&[]),
            3 => writer.finish_candidate().map(|_| ()),
            4 => {
                writer.set_bytes_for_test(MAX_BYTES - 106);
                writer.append_rows(&[row(); 1])
            }
            _ => writer.append_rows(&[row(); 511]),
        };
        assert!(result.is_err(), "case {case}");
        assert!(
            writer
                .append_state(CandidateFrameKind::OpenInterestState, &[1])
                .is_err()
        );
        assert!(writer.finish_candidate().is_err());
        assert_eq!(fs::read(writer.path()).unwrap(), before);
        drop(writer);
        fs::remove_dir_all(root).unwrap();
    }
}

fn row() -> v2_market_observation::RpiContinuationRow {
    v2_market_observation::RpiContinuationRow {
        receive_time_us: 1,
        total_quantity: 1.0,
        rpi_quantity: None,
        missing_provider_quantity: true,
    }
}

#[test]
fn interrupted_actual_write_keeps_failure_latched() {
    let (root, settings, scope) = super::spec::fixture(0);
    let mut writer = CandidateWriter::open(&root, settings.clone(), scope.clone()).unwrap();
    writer.interrupt_after_write_for_test();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || writer.append_state(CandidateFrameKind::OpenInterestState, &[1])
        ))
        .is_err()
    );
    assert_eq!(fs::metadata(writer.path()).unwrap().len(), 134);
    assert!(
        writer
            .append_state(CandidateFrameKind::ReferenceState, &[2])
            .is_err()
    );
    assert!(writer.finish_candidate().is_err());
    let path = writer.path().to_owned();
    drop(writer);
    assert!(inspect_candidate_framing(&path, settings, &scope).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unsupported_profile_precedes_namespace_creation() {
    let (root, settings, mut scope) = super::spec::fixture(0);
    let absent = root.join("not-created");
    scope.expected_rpi_rows = u32::MAX;
    assert!(CandidateWriter::open(&absent, settings.clone(), scope.clone()).is_err());
    assert!(!absent.exists());
    let mut candidate = settings.candidate().clone();
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 16384;
    let large = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .unwrap();
    scope.expected_rpi_rows = 0;
    assert!(CandidateWriter::open(&absent, large, scope).is_err());
    assert!(!absent.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn reader_rejects_lengths_before_reading_bodies_and_caps_total_bytes() {
    let (root, settings, scope, path, original) = super::spec::complete(0);
    let mut bytes = original[..79].to_vec();
    bytes.extend(u32::MAX.to_le_bytes());
    fs::write(&path, bytes).unwrap();
    assert!(
        inspect_candidate_framing(&path, settings.clone(), &scope)
            .unwrap_err()
            .contains("length exceeds bounds")
    );
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(MAX_BYTES + 1)
        .unwrap();
    assert!(
        inspect_candidate_framing(&path, settings, &scope)
            .unwrap_err()
            .contains("byte budget")
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn exclusive_namespace_preserves_existing_files_and_incomplete_candidates() {
    let (root, settings, scope) = super::spec::fixture(0);
    let writer = CandidateWriter::open(&root, settings.clone(), scope.clone()).unwrap();
    let path = writer.path().to_owned();
    let before = fs::read(&path).unwrap();
    assert!(CandidateWriter::open(&root, settings.clone(), scope.clone()).is_err());
    drop(writer);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(path.exists());
    let mut collision = scope.clone();
    collision.capture = crate::BaseCaptureRunId::new("X".repeat(128)).unwrap();
    collision.fence =
        v2_market_observation::continuation::ProcessingFence::new(scope.fence.instance(), u64::MAX);
    let name = collision.namespace(&settings);
    assert!(name.len() <= 239);
    let existing = root.join(name);
    fs::write(&existing, b"existing namespace file").unwrap();
    assert!(CandidateWriter::open(&root, settings.clone(), collision).is_err());
    assert_eq!(fs::read(existing).unwrap(), b"existing namespace file");
    let mut other = scope;
    other.admitted_at_us += 1;
    // Admission time is checked in the bytes; same parent fence cannot get a
    // second writable namespace by changing metadata.
    assert!(CandidateWriter::open(&root, settings, other).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn symlink_collision_does_not_touch_its_target() {
    let (root, settings, scope) = super::spec::fixture(0);
    let target = root.join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("state.candidate"), b"preserve").unwrap();
    std::os::unix::fs::symlink(&target, root.join(scope.namespace(&settings))).unwrap();
    assert!(CandidateWriter::open(&root, settings, scope).is_err());
    assert_eq!(
        fs::read(target.join("state.candidate")).unwrap(),
        b"preserve"
    );
    fs::remove_dir_all(root).unwrap();
}
