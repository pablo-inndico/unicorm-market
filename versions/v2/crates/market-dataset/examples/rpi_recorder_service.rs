//! Finite local service observation, not combined-load or live qualification.
#[cfg(all(feature = "roadmap-5e", feature = "continuation-file-test-support"))]
#[path = "rpi_recorder_service/fixture.rs"]
mod fixture;
#[cfg(all(feature = "roadmap-5e", feature = "continuation-file-test-support"))]
mod enabled {
    use super::fixture;
    use serde_json::{Value, json};
    use std::{
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };
    use v2_market_dataset::{
        BaseCaptureRunId, RpiDepthRecord, RpiDepthRecorder, RpiDepthRecorderAdmission as Admission,
        RpiDepthWriterProbe, RpiDepthWriterStage, read_rpi_depth_capture,
    };
    use v2_runtime_core::SharedSettingsSnapshot;

    fn point(
        label: &str,
        epoch: Instant,
        recorder: &RpiDepthRecorder,
        probe: &RpiDepthWriterProbe,
    ) -> Value {
        let p = recorder.pressure();
        let w = probe.snapshot();
        json!({"label":label,"elapsed_us":epoch.elapsed().as_micros(),
        "available":p.available,"depth":p.depth,"bytes":p.retained_bytes,
        "item_capacity":p.item_capacity,"byte_capacity":p.byte_capacity,
        "high_water":p.high_water,"byte_high_water":p.byte_high_water,
        "drops":p.drops,"overflow":p.lineage_overflow,"segments":p.segments,"records":p.records,
        "probe_invalid":w.invalid,"attached":w.attached_workers,"provisional":w.provisional,
        "stages":RpiDepthWriterStage::ALL.iter().zip(w.stages).map(|(stage,row)|json!({
            "stage":format!("{stage:?}"),"started":row.started,"succeeded":row.succeeded,
            "failed":row.failed,"inflight":row.inflight,"total_us":row.total_us,"max_us":row.max_us
        })).collect::<Vec<_>>()})
    }

    fn empty(recorder: &RpiDepthRecorder, expected: u64) -> bool {
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            let p = recorder.pressure();
            if p.depth == 0 && p.retained_bytes == 0 && p.records == expected {
                return true;
            }
            if !p.available {
                return false;
            }
            thread::sleep(Duration::from_micros(100));
        }
        false
    }

    fn admit(
        recorder: &RpiDepthRecorder,
        record: RpiDepthRecord,
        s: &SharedSettingsSnapshot,
        samples: &mut Vec<u64>,
        outcomes: &mut [u64; 4],
    ) -> bool {
        let start = Instant::now();
        let result = recorder.try_record(record, s.clone());
        samples.push(u64::try_from(start.elapsed().as_nanos()).unwrap());
        let index = match result {
            Admission::Accepted => 0,
            Admission::Full => 1,
            Admission::Disconnected => 2,
            Admission::StaleSettings => 3,
        };
        outcomes[index] += 1;
        result == Admission::Accepted
    }

    fn statistics(samples: &mut [u64]) -> Value {
        samples.sort_unstable();
        let rank = |p: usize| samples.get((samples.len() * p).div_ceil(100).saturating_sub(1));
        json!({"count":samples.len(),"p95":rank(95),"p99":rank(99),"max":samples.last(),
        "mean":(!samples.is_empty()).then(||samples.iter().sum::<u64>() / samples.len() as u64)})
    }

    pub(super) fn run() {
        let root = fixture::OwnedRoot::create();
        let s = fixture::settings();
        let inputs = fixture::Inputs::new(&s);
        let probe = RpiDepthWriterProbe::install(root.0.clone(), s.clone()).unwrap();
        assert!(Arc::ptr_eq(probe.settings_snapshot(), &s));
        let base = BaseCaptureRunId::new("rpi-service-local").unwrap();
        let recorder =
            RpiDepthRecorder::start(root.0.clone(), s.clone(), base.clone(), fixture::config(&s))
                .unwrap();
        let bootstrap = Instant::now();
        for record in [inputs.generation()].into_iter().chain(inputs.pair(0, 0)) {
            assert_eq!(recorder.try_record(record, s.clone()), Admission::Accepted);
        }
        let bootstrap_drained = empty(&recorder, 3);
        println!(
            "RPI_SERVICE_BOOTSTRAP {}",
            point("bootstrap", bootstrap, &recorder, &probe)
        );
        assert!(bootstrap_drained, "bootstrap must publish with sender open");

        let mut observation_samples = Vec::with_capacity(2000);
        let mut quality_samples = Vec::with_capacity(2000);
        let mut outcomes = [0_u64; 4];
        let mut points = Vec::with_capacity(11);
        let (mut slot, mut skipped, mut ordinal, mut quality_accepted) =
            (0_u64, 0_u64, 0_u64, 0_u64);
        let (mut observation_attempts, mut observation_accepted, mut quality_attempts) =
            (0_u64, 0_u64, 0_u64);
        let mut late_max_us = 0_u64;
        let mut scheduled_late_max_us = 0_u64;
        let mut last_pair_finish_us = 0_u128;
        let mut checkpoint_us = 250_000_u64;
        let epoch = Instant::now();
        points.push(point("admission_start", epoch, &recorder, &probe));
        while slot < 2000 {
            let deadline = epoch + Duration::from_micros(slot * 1000);
            thread::sleep(deadline.saturating_duration_since(Instant::now()));
            let elapsed_us = u64::try_from(epoch.elapsed().as_micros()).unwrap();
            scheduled_late_max_us =
                scheduled_late_max_us.max(elapsed_us.saturating_sub(slot * 1000));
            let due = (elapsed_us / 1000).max(slot);
            if due >= 2000 {
                skipped += 2000 - slot;
                break;
            }
            skipped += due - slot;
            late_max_us = late_max_us.max(elapsed_us - due * 1000);
            slot = due + 1;
            ordinal += 1;
            let [observation, quality] = inputs.pair(ordinal, due + 1);
            if epoch.elapsed() >= Duration::from_secs(2) {
                skipped += 2000 - due;
                break;
            }
            observation_attempts += 1;
            if !admit(
                &recorder,
                observation,
                &s,
                &mut observation_samples,
                &mut outcomes,
            ) {
                break;
            }
            observation_accepted += 1;
            quality_attempts += 1;
            if !admit(&recorder, quality, &s, &mut quality_samples, &mut outcomes) {
                break;
            }
            quality_accepted += 1;
            last_pair_finish_us = epoch.elapsed().as_micros();
            if elapsed_us >= checkpoint_us {
                points.push(point("admission_checkpoint", epoch, &recorder, &probe));
                checkpoint_us += 250_000;
            }
        }
        if outcomes[1..].iter().all(|n| *n == 0) {
            thread::sleep(
                (epoch + Duration::from_secs(2)).saturating_duration_since(Instant::now()),
            );
        }
        let admission_us = epoch.elapsed().as_micros();
        points.push(point("admission_end", epoch, &recorder, &probe));
        let drain_start = Instant::now();
        let drained = empty(&recorder, 3 + outcomes[0]);
        let drain_us = drain_start.elapsed().as_micros();
        let before_close = point("preclose", epoch, &recorder, &probe);
        let committed = recorder.pressure().records;
        let published_segments = recorder.pressure().segments;
        println!(
            "RPI_SERVICE_PRECLOSE {}",
            json!({"points":points,"preclose":before_close,
        "drained":drained,"drain_us":drain_us,"outcomes":outcomes})
        );
        let close_start = Instant::now();
        let closed = recorder.close();
        let close_us = close_start.elapsed().as_micros();
        let final_probe = probe.snapshot();
        let read_start = Instant::now();
        let capture = read_rpi_depth_capture(&root.0, &base, s.revision(), s.fingerprint());
        let read_us = read_start.elapsed().as_micros();
        let retained = capture.as_ref().map(|c| c.records.len()).ok();
        println!(
            "RPI_SERVICE_RESULT {}",
            json!({
                "nominal_slots":2000,"skipped_slots":skipped,"observation_attempts":observation_attempts,
                "observation_accepted":observation_accepted,"quality_attempts":quality_attempts,
                "quality_accepted":quality_accepted,
                "bootstrap_accepted":{"generation":1,"observation":1,"quality":1},"outcomes":outcomes,
                "unoffered_after_stop":2000-skipped-observation_attempts,
                "admission_us":admission_us,"slot_late_max_us":late_max_us,
                "scheduled_slot_late_max_us":scheduled_late_max_us,
                "last_pair_finish_us":last_pair_finish_us,
                "inflight_pair_overrun_us":last_pair_finish_us.saturating_sub(2_000_000),
                "observation_admit_wall_ns":statistics(&mut observation_samples),
                "quality_admit_wall_ns":statistics(&mut quality_samples),
                "points":points,"preclose":before_close,"drained":drained,"drain_us":drain_us,
                "close_us":close_us,"close_error":closed.as_ref().err(),"read_us":read_us,
                "read_error":capture.as_ref().err(),"retained_rows":retained,"committed_rows":committed,
                "joined_probe":format!("{final_probe:?}"),"settings_revision":s.revision(),
                "settings_fingerprint":s.fingerprint(),"live_or_combined_qualified":false
            })
        );
        closed.unwrap();
        let capture = capture.unwrap();
        assert!(drained, "open-sender reservation drain exceeded3s");
        assert_eq!(committed, 3 + outcomes[0]);
        assert_eq!(
            capture.losses.len() as u64 + capture.lineage_overflow,
            outcomes[1..].iter().sum::<u64>()
        );
        assert_eq!(capture.retention_truncated, published_segments > 2);
        assert_eq!(capture.segment_count, published_segments.min(2));
        let last = capture
            .records
            .iter()
            .filter_map(|r| match r {
                RpiDepthRecord::Observation(o) => Some(o.apply_ordinal()),
                _ => None,
            })
            .max();
        assert_eq!(last, Some(observation_accepted));
        assert!(!final_probe.invalid && final_probe.attached_workers == 1);
        assert!(
            final_probe
                .stages
                .iter()
                .all(|r| r.started == r.succeeded && r.failed == 0 && r.inflight == Some(0))
        );
        assert_eq!(
            outcomes[1..],
            [0, 0, 0],
            "first recorder rejection retained; do not retry unchanged"
        );
    }
}

fn main() {
    #[cfg(all(feature = "roadmap-5e", feature = "continuation-file-test-support"))]
    enabled::run();
    #[cfg(not(all(feature = "roadmap-5e", feature = "continuation-file-test-support")))]
    eprintln!("RPI_SERVICE_UNAVAILABLE: requires roadmap-5e,continuation-file-test-support");
}
