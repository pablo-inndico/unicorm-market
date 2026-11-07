//! Bounded TEST observation of actual queued ownership; never takes the payload.
use super::{queued_support::Read, *};
use crate::observation_pipeline::owner::continuation::custody_support::Record;
use std::sync::TryLockError;
use v2_market_observation::continuation::ProcessingFence;

#[derive(Clone)]
pub(super) struct Seen {
    pub intent: Arc<Intent>,
    pub parent: Arc<AtomicBool>,
    pub child: Arc<AtomicBool>,
    pub record: Arc<Record>,
    pub address: usize,
    pub fence: ProcessingFence,
    pub admitted_at_us: u64,
}
pub(super) enum Sample {
    Pending,
    Contended,
    Poisoned(&'static str),
    Ready(Seen),
}
pub(super) fn sample(c: &Control, expected: &BaseCaptureRunId) -> Result<Sample, &'static str> {
    if c.queued_probe.faulted() {
        return Err("queued probe fault");
    }
    // This guard ends inside read(), before acquiring Meta.
    let record = match c.queued_probe.read() {
        Read::Ready(record) => record,
        Read::Contended => return Ok(Sample::Contended),
        Read::Poisoned => return Ok(Sample::Poisoned("queued probe poisoned")),
    };
    let state = match c.state.try_lock() {
        Ok(state) => state,
        Err(TryLockError::WouldBlock) => return Ok(Sample::Contended),
        Err(TryLockError::Poisoned(_)) => return Ok(Sample::Poisoned("queued Meta poisoned")),
    };
    // Only fixed copies/handle clones and static errors under Meta; no formatting.
    let result = (|| {
        let Some(q) = state.queued.as_ref() else {
            return if state.active.is_none() && record.is_none() {
                Ok(Sample::Pending)
            } else {
                Err("original queued payload disappeared")
            };
        };
        let capture = q.capture.as_deref().ok_or("queued capture missing")?;
        let record = record.ok_or("queued marker missing")?;
        if !capture
            .destruction_record_for_test()
            .is_some_and(|r| Arc::ptr_eq(r, &record))
        {
            return Err("queued marker replaced");
        }
        let header = capture.as_ref();
        if q.intent.capture.as_ref() != expected {
            return Err("queued capture identity");
        }
        if !Arc::ptr_eq(&q.intent.settings, &c.settings)
            || !Arc::ptr_eq(&header.settings, &c.settings)
            || !Arc::ptr_eq(&state.status.settings, &c.settings)
        {
            return Err("queued full Settings identity");
        }
        let active = state.active.as_ref().ok_or("queued active claim missing")?;
        if active.serial != q.intent.serial || !Arc::ptr_eq(&active.parent, &q.parent) {
            return Err("queued original active claim replaced");
        }
        if header
            .rpi
            .domain
            .is_none_or(|r| r.retained_samples != 32 || r.last_sequence != Some(32))
        {
            return Err("queued original row range");
        }
        if state.status.rows_written != 0
            || state.status.frames_completed != 0
            || state.status.path.is_some()
            || state.status.phase == Phase::Complete
            || state.quarantined
        {
            return Err("queued capture credited export work");
        }
        Ok(Sample::Ready(Seen {
            intent: q.intent.clone(),
            parent: q.parent.clone(),
            child: c.child.get().ok_or("queued child unbound")?.clone(),
            record,
            address: capture as *const ParentCapture as usize,
            fence: header.fence,
            admitted_at_us: header.admitted_at_us,
        }))
    })();
    drop(state);
    result
}
pub(super) fn same(a: &Seen, b: &Seen) -> Result<(), &'static str> {
    if !Arc::ptr_eq(&a.intent, &b.intent)
        || a.intent.serial != b.intent.serial
        || !Arc::ptr_eq(&a.intent.settings, &b.intent.settings)
    {
        return Err("original queued Intent changed");
    }
    if !Arc::ptr_eq(&a.parent, &b.parent) || !Arc::ptr_eq(&a.child, &b.child) {
        return Err("original queued actor handle changed");
    }
    if a.address != b.address || a.fence != b.fence || a.admitted_at_us != b.admitted_at_us {
        return Err("original queued Box/fence/cut changed");
    }
    if !Arc::ptr_eq(&a.record, &b.record) {
        return Err("original queued witness changed");
    }
    Ok(())
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::observation_pipeline::owner::continuation::control_spec::with_owner;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    fn queued(
        f: &crate::observation_pipeline::owner::continuation::control_spec::Fixture,
    ) -> (Arc<Control>, super::super::queued_support::Gate) {
        let (c, _, intent) = super::super::spec::component_control(
            f.settings().clone(),
            &f.capture_id(),
            f.running(),
        );
        c.released(intent.serial);
        c.state.lock().unwrap().status.phase = Phase::Requested;
        let gate = c
            .queued_probe
            .hold(c.clone())
            .unwrap_or_else(|_| panic!("probe refused"));
        c.capture(f.running(), |_| Ok(Some(f.capture())));
        (c, gate)
    }
    fn ready(c: &Control, id: &BaseCaptureRunId) -> Seen {
        match sample(c, id).unwrap() {
            Sample::Ready(v) => v,
            _ => panic!("not queued"),
        }
    }
    #[test]
    fn original_identity_accepts_itself_and_rejects_each_changed_key() {
        with_owner("queued-snapshot-identity", |f| {
            for sequence in 1..=32 {
                f.apply(0, sequence);
            }
            let (c, gate) = queued(f);
            let a = ready(&c, &f.capture_id());
            assert!(same(&a, &a).is_ok());
            f.apply(0, 33);
            let other_fence = f.capture().as_ref().fence;
            for key in 0..7 {
                let mut b = a.clone();
                match key {
                    0 => {
                        b.intent = Arc::new(Intent {
                            serial: a.intent.serial,
                            capture: a.intent.capture.clone(),
                            settings: a.intent.settings.clone(),
                        })
                    }
                    1 => b.parent = Arc::new(AtomicBool::new(true)),
                    2 => b.child = Arc::new(AtomicBool::new(true)),
                    3 => b.address ^= 1,
                    4 => b.fence = other_fence,
                    5 => b.admitted_at_us += 1,
                    _ => b.record = Arc::new(Record::default()),
                }
                assert!(same(&a, &b).is_err(), "accepted changed key {key}");
            }
            drop(gate);
            assert!(Worker::new(c.clone()).retire(true));
        });
    }
    #[test]
    fn actual_meta_contention_is_distinct_from_missing_or_replaced_evidence() {
        with_owner("queued-snapshot-evidence", |f| {
            for sequence in 1..=32 {
                f.apply(0, sequence);
            }
            let (c, gate) = queued(f);
            let mut held = c.state.lock().unwrap();
            assert!(matches!(
                sample(&c, &f.capture_id()).unwrap(),
                Sample::Contended
            ));
            held.active.as_mut().unwrap().serial += 1;
            drop(held);
            assert!(matches!(
                sample(&c, &f.capture_id()),
                Err("queued original active claim replaced")
            ));
            let mut held = c.state.lock().unwrap();
            held.active.as_mut().unwrap().serial -= 1;
            let original = held
                .queued
                .as_mut()
                .unwrap()
                .capture
                .replace(Box::new(f.capture()));
            drop(held);
            assert!(matches!(
                sample(&c, &f.capture_id()),
                Err("queued marker replaced")
            ));
            let replaced = {
                let mut held = c.state.lock().unwrap();
                std::mem::replace(&mut held.queued.as_mut().unwrap().capture, original)
            };
            drop(replaced);
            drop(gate);
            assert!(Worker::new(c.clone()).retire(true));
        });
    }
    #[test]
    fn poisoned_meta_never_returns_pending_or_ready() {
        with_owner("queued-snapshot-poison", |f| {
            let (c, _, _) = super::super::spec::component_control(
                f.settings().clone(),
                &f.capture_id(),
                f.running(),
            );
            assert!(
                catch_unwind(AssertUnwindSafe(|| {
                    let _held = c.state.lock().unwrap();
                    panic!("controlled queued Meta poison");
                }))
                .is_err()
            );
            assert!(matches!(
                sample(&c, &f.capture_id()),
                Ok(Sample::Poisoned("queued Meta poisoned"))
            ));
        });
    }
}
