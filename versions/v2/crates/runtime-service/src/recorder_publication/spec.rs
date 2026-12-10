//! Controlled port inputs: no native actor, dataset or Binance dependency.
use super::*;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn settings() -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.enabled = true;
    SettingsPort::new().apply(candidate).unwrap()
}
fn snapshot(s: &SharedSettingsSnapshot, id: &str) -> DatasetRecorderStatus {
    let mut value = crate::evidence_recorder::empty_recorder_status();
    value.source_revision = s.revision();
    value.source_fingerprint = s.fingerprint();
    value.capture_run_id = id.to_owned();
    value
}
fn ready() -> (RecorderPublication, SharedSettingsSnapshot) {
    let s = settings();
    let p = RecorderPublication::new(Arc::new(RwLock::new(
        crate::evidence_recorder::empty_recorder_status(),
    )));
    p.begin_prepare(&s, None);
    assert!(p.prepared(&s));
    p.publish(Some(s.clone()), snapshot(&s, "control-a"));
    (p, s)
}
#[test]
fn diagnostic_write_cannot_refuse_an_eligible_capture() {
    let (p, s) = ready();
    let link = p.link();
    let metadata = link.metadata();
    let held = metadata.write().unwrap();
    let result = link.with_ready(&s, |v| {
        assert!(Arc::ptr_eq(v.settings, &s));
        v.capture_id.as_str() == "control-a"
    });
    drop(held);
    assert_eq!(
        result,
        Ok(true),
        "diagnostic publication lost an eligible capture"
    );
}
#[test]
fn steady_statistics_do_not_write_control_or_advance_revision() {
    let (p, s) = ready();
    let link = p.link();
    let held = link.state.read().unwrap();
    let revision = held.revision;
    let mut next = snapshot(&s, "control-a");
    next.records = 123;
    next.queue.depth = 17;
    next.manifest_complete = false;
    let (sender, receiver) = mpsc::channel();
    let worker = thread::spawn(move || {
        p.publish(Some(s), next);
        assert!(sender.send(p).is_ok());
    });
    let first = receiver.recv_timeout(Duration::from_micros(2_000_000));
    let completed_under_read = first.is_ok();
    drop(held); // Always unblock a faulty unconditional control writer before asserting.
    let p = first.unwrap_or_else(|_| {
        receiver
            .recv_timeout(Duration::from_micros(2_000_000))
            .unwrap()
    });
    worker.join().unwrap();
    assert!(completed_under_read);
    assert_eq!(link.state.read().unwrap().revision, revision);
    assert_eq!(p.read().unwrap().records, 123);
}
#[test]
fn failed_preparation_cannot_reopen_a_healthy_retained_recorder() {
    let (p, old) = ready();
    let mut candidate = old.candidate().clone();
    candidate.leverage += 1.0;
    let next = SettingsPort::new().apply(candidate).unwrap();
    p.begin_prepare(&next, Some(&old));
    assert_eq!(
        p.link().with_ready(&old, |_| ()),
        Err(CaptureControlError::Unavailable)
    );
    p.preparation_failed();
    p.write().unwrap().last_error = Some("prepare failed".to_owned());
    p.publish(Some(old.clone()), snapshot(&old, "control-a"));
    assert!(p.has_preparation_failure());
    assert_eq!(
        p.read().unwrap().last_error.as_deref(),
        Some("prepare failed")
    );
    assert!(p.link().with_ready(&old, |_| ()).is_err());
    assert!(p.prepared(&next));
    p.publish(Some(next.clone()), snapshot(&next, "control-b"));
    assert_eq!(
        p.link().with_ready(&old, |_| ()),
        Err(CaptureControlError::IdentityMismatch)
    );
    assert_eq!(
        p.link()
            .with_ready(&next, |v| v.capture_id.as_str() == "control-b"),
        Ok(true)
    );
}
#[test]
fn invalid_native_identity_rejects_without_using_counters_as_authority() {
    for branch in 0..4 {
        let (p, s) = ready();
        let mut observed = snapshot(&s, "control-a");
        match branch {
            0 => observed.source_revision += 1,
            1 => observed.source_fingerprint ^= 1,
            2 => observed.capture_run_id.clear(),
            _ => observed.last_error = Some("native failed".to_owned()),
        }
        p.publish(Some(s.clone()), observed);
        assert_eq!(
            p.link().with_ready(&s, |_| ()),
            Err(CaptureControlError::Unavailable)
        );
    }
    let (p, s) = ready();
    let foreign = Arc::new((*s).clone());
    assert_eq!(
        p.link().with_ready(&foreign, |_| ()),
        Err(CaptureControlError::IdentityMismatch)
    );
    p.publish(Some(foreign), snapshot(&s, "control-a"));
    assert!(p.link().with_ready(&s, |_| ()).is_err());
}
#[test]
fn poisoned_control_is_never_recovered_to_grant_ready() {
    let (p, s) = ready();
    let link = p.link();
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _held = link.state.write().unwrap();
            panic!("controlled control poison");
        }))
        .is_err()
    );
    p.publish(Some(s.clone()), snapshot(&s, "control-a"));
    assert_eq!(
        link.with_ready(&s, |_| ()),
        Err(CaptureControlError::ControlPoisoned)
    );
    p.close();
}
struct Selected {
    link: RecorderCaptureLink,
    dropped_under_read: Arc<AtomicBool>,
}
impl Drop for Selected {
    fn drop(&mut self) {
        self.dropped_under_read
            .store(self.link.state.try_write().is_err(), Ordering::Release);
    }
}
#[test]
fn post_registration_poison_drops_selection_before_control_guard() {
    let (p, s) = ready();
    let link = p.link();
    let dropped = Arc::new(AtomicBool::new(false));
    let mut writable = false;
    let result = link.with_ready(&s, |_| {
        if let Ok(guard) = link.metadata.try_write() {
            writable = true;
            assert!(
                catch_unwind(AssertUnwindSafe(move || {
                    let _held = guard;
                    panic!("controlled metadata poison during registration");
                }))
                .is_err()
            );
        }
        Selected {
            link: link.clone(),
            dropped_under_read: dropped.clone(),
        }
    });
    let rejected = matches!(result, Err(CaptureControlError::MetadataPoisoned));
    drop(result);
    assert!(writable, "registration held the diagnostic statistics lock");
    assert!(rejected);
    assert!(dropped.load(Ordering::Acquire));
}
struct NativeDropProbe {
    link: RecorderCaptureLink,
    settings: SharedSettingsSnapshot,
    revoked: Arc<AtomicBool>,
}
impl Drop for NativeDropProbe {
    fn drop(&mut self) {
        self.revoked.store(
            self.link.with_ready(&self.settings, |_| ()).is_err(),
            Ordering::Release,
        );
    }
}
#[test]
fn owning_guard_revokes_before_native_drop_on_normal_exit_and_unwind() {
    let mut outcomes = Vec::new();
    for unwind in [false, true] {
        let (p, s) = ready();
        let revoked = Arc::new(AtomicBool::new(false));
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _owner = p.own(NativeDropProbe {
                link: p.link(),
                settings: s.clone(),
                revoked: revoked.clone(),
            });
            if unwind {
                panic!("controlled owner unwind");
            }
        }));
        assert_eq!(outcome.is_err(), unwind);
        outcomes.push(revoked.load(Ordering::Acquire));
    }
    assert_eq!(
        outcomes,
        [true, true],
        "native value dropped while capture authority remained ready"
    );
}
#[test]
fn closed_and_exhausted_publications_cannot_reopen() {
    let (p, s) = ready();
    p.close();
    p.begin_prepare(&s, Some(&s));
    assert!(!p.prepared(&s));
    p.publish(Some(s.clone()), snapshot(&s, "control-a"));
    assert!(p.link().with_ready(&s, |_| ()).is_err());
    let (p, s) = ready();
    p.link.state.write().unwrap().revision = u64::MAX;
    p.revoke();
    p.publish(Some(s.clone()), snapshot(&s, "control-a"));
    assert!(p.link().with_ready(&s, |_| ()).is_err());
}
