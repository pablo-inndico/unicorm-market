use crate::observation::continuation::{
    CandidateFrameKind as Kind, CandidateWriter, spec::fixture,
};
use std::{
    fs::{self, OpenOptions},
    os::fd::AsRawFd,
    sync::Arc,
};

struct PanicMarker(Arc<std::sync::atomic::AtomicUsize>);
impl Drop for PanicMarker {
    fn drop(&mut self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[test]
fn opaque_arm_refusal_returns_exact_payload_and_never_replaces_an_armed_one() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for mode in ["armed", "advanced", "broken", "ended"] {
        let (root, settings, scope) = fixture(0);
        let mut writer = CandidateWriter::open(&root, settings, scope).unwrap();
        let first = Arc::new(AtomicUsize::new(0));
        match mode {
            "armed" => assert!(
                writer
                    .interrupt_after_write_with_payload_for_test(Box::new(PanicMarker(
                        first.clone()
                    )))
                    .is_ok()
            ),
            "advanced" => writer.append_state(Kind::OpenInterestState, &[7]).unwrap(),
            "broken" => writer.invalidate(),
            "ended" => {
                crate::observation::continuation::spec::headers(&mut writer);
                writer.finish_candidate().unwrap();
            }
            _ => unreachable!(),
        }
        let second = Arc::new(AtomicUsize::new(0));
        let returned = writer
            .interrupt_after_write_with_payload_for_test(Box::new(PanicMarker(second.clone())))
            .err();
        let same = returned
            .as_ref()
            .and_then(|p| p.downcast_ref::<PanicMarker>())
            .is_some_and(|p| Arc::ptr_eq(&p.0, &second));
        let untouched = (first.load(Ordering::SeqCst), second.load(Ordering::SeqCst));
        drop(returned);
        drop(writer);
        assert!(
            same,
            "{mode}: refusal lost/replaced the original caller payload"
        );
        assert_eq!(untouched, (0, 0), "{mode}: arm disposed an opaque payload");
        assert_eq!(second.load(Ordering::SeqCst), 1);
        assert_eq!(first.load(Ordering::SeqCst), usize::from(mode == "armed"));
    }
}

#[test]
fn errors_before_actual_write_and_unconsumed_arm_keep_payload_until_writer_teardown() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for mode in ["unconsumed", "validation", "write"] {
        let (root, settings, scope) = fixture(0);
        let mut writer = CandidateWriter::open(&root, settings, scope).unwrap();
        let path = writer.path().to_owned();
        let prefix = fs::read(&path).unwrap();
        let original = if mode == "write" {
            Some(
                writer
                    .substitute_fresh_file_for_test(std::fs::File::open(&path).unwrap())
                    .unwrap(),
            )
        } else {
            None
        };
        let count = Arc::new(AtomicUsize::new(0));
        assert!(
            writer
                .interrupt_after_write_with_payload_for_test(Box::new(PanicMarker(count.clone())))
                .is_ok()
        );
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match mode {
            "validation" => writer.append_state(Kind::ReferenceState, &[7]),
            "write" => writer.append_state(Kind::OpenInterestState, &[7]),
            _ => Ok(()),
        }));
        let expected = matches!(caught, Ok(Ok(()))) == (mode == "unconsumed") && caught.is_ok();
        let before = count.load(Ordering::SeqCst);
        let unchanged = fs::read(&path).unwrap() == prefix;
        drop(caught);
        drop(original);
        drop(writer);
        assert!(
            expected && unchanged,
            "{mode}: unexpected hook/bytes before a successful write"
        );
        assert_eq!(
            before, 0,
            "{mode}: opaque payload disposed before writer teardown"
        );
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn fresh_arm_panics_after_actual_bytes_and_preserves_failure_latch() {
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        sync::atomic::{AtomicUsize, Ordering},
    };
    let (root, settings, scope) = fixture(0);
    let mut writer = CandidateWriter::open(&root, settings, scope).unwrap();
    let path = writer.path().to_owned();
    let prefix = fs::read(&path).unwrap();
    let before = (
        writer.bytes,
        writer.sequence,
        writer.next_state,
        writer.rows,
    );
    let count = Arc::new(AtomicUsize::new(0));
    let arm =
        writer.interrupt_after_write_with_payload_for_test(Box::new(PanicMarker(count.clone())));
    let armed = arm.is_ok();
    drop(arm); // A refused payload is disposed explicitly, before final assertions.
    let caught = catch_unwind(AssertUnwindSafe(|| {
        writer.append_state(Kind::OpenInterestState, &[7])
    }));
    let same_payload = caught
        .as_ref()
        .err()
        .and_then(|p| p.downcast_ref::<PanicMarker>())
        .is_some_and(|p| Arc::ptr_eq(&p.0, &count));
    let unchanged = before
        == (
            writer.bytes,
            writer.sequence,
            writer.next_state,
            writer.rows,
        );
    let bytes = fs::read(&path).unwrap();
    let verified = crate::observation::continuation::frame::verify(&bytes[prefix.len()..], 1)
        .is_ok_and(|(kind, payload)| kind == Kind::OpenInterestState && payload == [7]);
    let append_rejected = writer.append_state(Kind::ReferenceState, &[8]).is_err();
    let end_rejected = writer.finish_candidate().is_err();
    drop(caught);
    drop(writer);
    assert!(armed, "fresh writer refused intended one-shot payload arm");
    assert!(
        same_payload,
        "actual write did not unwind with the original payload"
    );
    assert!(
        bytes.starts_with(&prefix) && verified,
        "missing genuine first frame/checksum"
    );
    assert!(
        unchanged && append_rejected && end_rejected,
        "unwind cleared the failure latch or advanced accounting"
    );
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "opaque payload was lost or disposed twice"
    );
}

#[test]
fn fresh_substitution_returns_original_file_and_preserves_scope() {
    let (root, settings, scope) = fixture(0);
    let mut writer = CandidateWriter::open(&root, settings.clone(), scope.clone()).unwrap();
    let original_path = writer.path().to_owned();
    let original_length = fs::metadata(&original_path).unwrap().len();
    let replacement_path = root.join("replacement");
    let replacement = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&replacement_path)
        .unwrap();
    let original = writer.substitute_fresh_file_for_test(replacement).unwrap();
    assert_eq!(original.metadata().unwrap().len(), original_length);
    assert_eq!(writer.path(), original_path);
    assert!(Arc::ptr_eq(writer.settings(), &settings));
    assert_eq!(writer.scope(), &scope);
    writer.append_state(Kind::OpenInterestState, &[7]).unwrap();
    assert_eq!(fs::metadata(&original_path).unwrap().len(), original_length);
    assert!(fs::metadata(&replacement_path).unwrap().len() > 0);
    drop(original);
    drop(writer);
}

#[test]
fn broken_and_ended_writers_return_rejected_descriptor_and_keep_failure_latch() {
    for ended in [false, true] {
        let (root, settings, scope) = fixture(0);
        let mut writer = CandidateWriter::open(&root, settings.clone(), scope.clone()).unwrap();
        if ended {
            crate::observation::continuation::spec::headers(&mut writer);
            writer.finish_candidate().unwrap();
        } else {
            writer.invalidate();
        }
        let length = fs::metadata(writer.path()).unwrap().len();
        let replacement_path = root.join("replacement");
        let replacement = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&replacement_path)
            .unwrap();
        let descriptor = replacement.as_raw_fd();
        let returned = writer
            .substitute_fresh_file_for_test(replacement)
            .unwrap_err();
        assert_eq!(returned.as_raw_fd(), descriptor);
        assert!(Arc::ptr_eq(writer.settings(), &settings));
        assert_eq!(writer.scope(), &scope);
        assert!(writer.append_state(Kind::OpenInterestState, &[7]).is_err());
        assert!(writer.finish_candidate().is_err());
        assert_eq!(fs::metadata(writer.path()).unwrap().len(), length);
        assert_eq!(fs::metadata(&replacement_path).unwrap().len(), 0);
        drop(returned);
        drop(writer);
    }
}

#[test]
fn advanced_writer_refuses_substitution_without_changing_file_scope_or_latch() {
    let (root, settings, scope) = fixture(0);
    let mut writer = CandidateWriter::open(&root, settings.clone(), scope.clone()).unwrap();
    writer.append_state(Kind::OpenInterestState, &[7]).unwrap();
    let replacement_path = root.join("replacement");
    let replacement = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&replacement_path)
        .unwrap();
    let descriptor = replacement.as_raw_fd();
    let before = fs::metadata(writer.path()).unwrap().len();
    let result = writer.substitute_fresh_file_for_test(replacement);
    assert!(
        result.is_err(),
        "advanced writer accepted an untrusted File substitution"
    );
    let returned = result.unwrap_err();
    assert_eq!(returned.as_raw_fd(), descriptor);
    assert!(Arc::ptr_eq(writer.settings(), &settings));
    assert_eq!(writer.scope(), &scope);
    writer.append_state(Kind::ReferenceState, &[8]).unwrap();
    assert!(fs::metadata(writer.path()).unwrap().len() > before);
    assert_eq!(fs::metadata(&replacement_path).unwrap().len(), 0);
    drop(returned);
    drop(writer);
}
