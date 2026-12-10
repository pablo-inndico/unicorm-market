//! Independent paced producers keep sampled/RPI arrivals separate from canonical work.
use super::{Fixture, inputs, wait};
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

pub(super) fn rpi(f: &Fixture, epoch: Instant, cancel: &AtomicBool) -> (u64, u64) {
    let (mut sent, mut late) = (0, 0);
    for tick in 0..60_000 {
        let deadline = epoch + Duration::from_millis(tick);
        if !wait(deadline, cancel) {
            return (sent, late);
        }
        late += u64::from(deadline.elapsed() >= Duration::from_millis(1));
        if tick % 1000 == 0 || !f.rpi.started() {
            println!(
                "JOINT_WRITER_PROBE tick={tick} campaign_elapsed_us={} snapshot={:?}",
                epoch.elapsed().as_micros(),
                v2_market_dataset::RpiDepthWriterProbe::current().map(|p| p.snapshot())
            );
            if let crate::observation_pipeline::rpi_depth_status::RpiDepthStateCacheRead::Ready(
                Some(v),
            ) = f.pipeline.rpi_supervisor.try_snapshot()
            {
                let base = f.kernel.evidence.status().recorder;
                println!(
                    "JOINT_RPI_PRESSURE tick={tick} ingress={:?} recorder={:?} quality={:?} base_capture={} base_revision={} base_fingerprint={} base_error={:?}",
                    v.ingress_pressure,
                    v.recorder_pressure,
                    v.quality,
                    base.capture_run_id,
                    base.source_revision,
                    base.source_fingerprint,
                    base.last_error
                );
            }
            assert!(
                f.rpi.started(),
                "RPI restarted under joint recording load; see actual pressure snapshot"
            );
        }
        for _ in 0..if (30_000..35_000).contains(&tick) {
            2
        } else {
            1
        } {
            let delivered = f.rpi.emit(crate::now_us());
            if !delivered {
                println!(
                    "JOINT_RPI_REFUSAL provisional=true tick={tick} producer_emitted={sent} producer_refused=1 campaign_elapsed_us={} deadline_lateness_us={} writer={:?}",
                    epoch.elapsed().as_micros(),
                    deadline.elapsed().as_micros(),
                    v2_market_dataset::RpiDepthWriterProbe::current().map(|p| p.snapshot())
                );
                if let crate::observation_pipeline::rpi_depth_status::RpiDepthStateCacheRead::Ready(Some(v)) = f.pipeline.rpi_supervisor.try_snapshot() {
                    println!("JOINT_RPI_REFUSAL_CACHED apply_ordinal={:?} ingress={:?} recorder={:?} quality={:?}", v.book.as_ref().map(|b| b.apply_ordinal), v.ingress_pressure, v.recorder_pressure, v.quality);
                }
            }
            assert!(delivered, "bounded independent RPI source refused");
            sent += 1;
        }
    }
    (sent, late)
}
pub(super) fn sampled(f: &Fixture, epoch: Instant, cancel: &AtomicBool) -> (u64, u64, u64) {
    let end = f
        .pipeline
        .snapshot()
        .unwrap()
        .global_account
        .unwrap()
        .latest
        .unwrap()
        .details
        .period_end_us;
    let history_start = (crate::now_us() / 300_000_000 - 651) * 300_000_000;
    let (mut sent, mut late, mut deferred) = (0, 0, 0);
    for tick in 0..1200 {
        if tick % 2 != 0 && !(600..700).contains(&tick) {
            continue;
        }
        let deadline = epoch + Duration::from_millis(tick * 50);
        if !wait(deadline, cancel) {
            return (sent, late, deferred);
        }
        late += u64::from(deadline.elapsed() >= Duration::from_millis(50));
        sent += 1;
        let now = crate::now_us();
        assert!(
            crate::workers_market::accept_polled_event(
                &f.kernel.state,
                &f.kernel.projection,
                &f.kernel.evidence,
                Some(inputs::open_interest(&f.kernel.settings, now, sent + 1)),
                None,
                &f.pipeline
            )
            .is_none()
        );
        let ratio = 1.0 + sent as f64 / 100.0;
        deferred += admit("F1", || f.f1.emit(crate::now_us(), end, ratio));
        deferred += admit("F2", || {
            match f.f2.emit_period(crate::now_us(), end, ratio) {
                Ok(_) => true,
                Err(
                    v2_market_data_binance::positioning::TopTraderAccountCustodyError::Unavailable,
                ) => false,
                Err(e) => panic!("unexpected F2 refusal: {e:?}"),
            }
        });
        deferred += admit("F3", || {
            match f.f3.emit_period(crate::now_us(), end, ratio) {
                Ok(_) => true,
                Err(
                    v2_market_data_binance::positioning::TopTraderPositionCustodyError::Unavailable,
                ) => false,
                Err(e) => panic!("unexpected F3 refusal: {e:?}"),
            }
        });
        f.reference.emit(crate::now_us());
        assert!(
            f.history
                .emit(crate::now_us(), history_start + (sent - 1) * 300_000_000)
        );
    }
    (sent, late, deferred)
}
fn admit(label: &str, mut send: impl FnMut() -> bool) -> u64 {
    let deadline = Instant::now() + Duration::from_millis(5);
    let mut refused = 0;
    while !send() {
        refused += 1;
        assert!(
            Instant::now() < deadline,
            "{label} binding unavailable for5ms"
        );
        std::thread::yield_now();
    }
    refused
}
