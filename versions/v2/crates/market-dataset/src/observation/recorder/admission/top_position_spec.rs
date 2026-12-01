use super::*;
use crate::observation::{
    BaseCaptureRunId, ObservationRecord, RecorderTestGate, read_observation_family,
};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use v2_market_observation::{
    positioning::top_position::{
        TOP_TRADER_POSITION_PERIOD_US as P, TopTraderPositionRatioDetails,
    },
    *,
};
use v2_runtime_core::{MeasurementUnit, SettingsCandidate, SettingsPort};
const FAMILY: ObservationFamily = ObservationFamily::TopTraderPositionRatio;
static NEXT: AtomicU64 = AtomicU64::new(1);
struct Fixture {
    recorder: Option<ObservationRecorderSet>,
    gate: Option<RecorderTestGate>,
    root: PathBuf,
    id: BaseCaptureRunId,
    owned: bool,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "v2-f3-admission-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut f = Self {
            recorder: None,
            gate: None,
            root,
            id: BaseCaptureRunId::new("f3-admission-unit").unwrap(),
            owned: false,
        };
        std::fs::create_dir(&f.root).unwrap();
        f.owned = true;
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.top_trader_position_ratio_sampler = true;
        c.observation_policy.companion_recording_enabled = true;
        c.observation_policy.sampled_queue_capacity = 1;
        let s = SettingsPort::new().apply(c).unwrap();
        let (r, gate) = ObservationRecorderSet::start_with_blocked_family(
            f.root.clone(),
            s,
            f.id.clone(),
            1,
            4,
            FAMILY,
        )
        .unwrap();
        f.recorder = Some(r);
        f.gate = Some(gate);
        assert_eq!(
            f.recorder()
                .families
                .iter()
                .filter(|f| f.lifecycle.read().unwrap().handle.is_some())
                .count(),
            1
        );
        f
    }
    fn recorder(&self) -> &ObservationRecorderSet {
        self.recorder.as_ref().unwrap()
    }
    fn cleanup(&mut self) {
        assert!(
            self.recorder.is_none(),
            "worker must be joined before removal"
        );
        std::fs::remove_dir_all(&self.root).unwrap();
        assert!(!self.root.exists(), "owned root residue");
        self.owned = false;
        println!("F3_ADMISSION_ROOT_REMOVED");
    }
    fn close(&mut self) -> bool {
        self.gate.as_ref().unwrap().release();
        let recorder = self.recorder.as_mut().unwrap();
        let ok = recorder.close_in_place().is_ok();
        assert!(recorder.shutdown_complete(), "native shutdown incomplete");
        drop(self.recorder.take());
        let (bytes, files) = footprint(&self.root);
        assert!(
            bytes <= 2 * 1024 * 1024 && files <= 64,
            "owned storage exceeded: {bytes} bytes/{files} files"
        );
        println!("F3_ADMISSION_STORAGE bytes={bytes} files={files} joined=true");
        ok
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(g) = &self.gate {
            g.release();
        }
        if let Some(r) = self.recorder.take() {
            let _ = r.close();
        }
        if self.owned {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
fn footprint(root: &Path) -> (u64, usize) {
    let mut total = (0, 0);
    for e in std::fs::read_dir(root).unwrap() {
        let e = e.unwrap();
        let m = e.metadata().unwrap();
        let (b, f) = if m.is_dir() {
            footprint(&e.path())
        } else {
            (m.len(), 1)
        };
        total.0 += b;
        total.1 += f;
    }
    total
}
fn row(
    s: &SharedSettingsSnapshot,
) -> (
    TypedObservation,
    MetricSnapshot,
    TopTraderPositionRecordContext,
) {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    let input = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            FAMILY,
            ProviderSampleIdentity::new(source, 0, P, P + 20).unwrap(),
            [],
        ),
        ObservationPayload::TopTraderPositionRatioDetails(TopTraderPositionRatioDetails {
            long_short_ratio: 4.0,
            long_position_fraction: 0.4,
            short_position_fraction: 0.6,
            period_us: P,
            period_end_us: P,
            request_started_us: P + 10,
            request_sequence: 1,
        }),
    );
    let metric = MetricSnapshot {
        identity: MetricIdentity::new(
            MetricId::TopTraderPositionRatioChange,
            FormulaId::RatioChangeV1,
            MeasurementUnit::Ratio,
            P,
        )
        .unwrap(),
        value: None,
        observed_at_us: P + 30,
        availability: ObservationAvailability::Warming,
        limitations: LimitationSet::from_codes([LimitationCode::NotComparablePeriod]),
    };
    (
        input,
        metric,
        TopTraderPositionRecordContext {
            application_ordinal: 1,
            admitted_at_us: P + 30,
        },
    )
}
#[test]
#[ignore = "owned native file fixture; explicit artifact/resource admission required"]
fn native_f3_admission_preserves_full_arc_and_exact_context_once() {
    let mut f = Fixture::new();
    let r = f.recorder();
    let s = r.settings_snapshot().clone();
    let foreign = SettingsPort::new().apply(s.candidate().clone()).unwrap();
    assert_eq!(
        (s.revision(), s.fingerprint()),
        (foreign.revision(), foreign.fingerprint())
    );
    assert!(!std::sync::Arc::ptr_eq(&s, &foreign));
    let (input, metric, ctx) = row(&s);
    assert_eq!(
        r.try_record_top_position_lazy(input, foreign, || panic!("foreign Arc materialized")),
        ObservationAdmission::StaleSettings
    );
    assert_eq!(
        r.try_record_top_position_lazy(input, s.clone(), || Some((metric, ctx))),
        ObservationAdmission::Accepted
    );
    assert!(f.close());
    let capture =
        read_observation_family(&f.root, &f.id, s.revision(), s.fingerprint(), FAMILY).unwrap();
    assert!(capture.incomplete.is_none());
    assert_eq!(capture.records.len(), 1);
    assert_eq!(
        capture.records[0],
        ObservationRecord::with_top_position(input, metric, ctx)
    );
    f.cleanup();
}
#[test]
#[ignore = "owned native file fixture; explicit artifact/resource admission required"]
fn native_f3_full_queue_never_materializes_and_cannot_complete() {
    let mut f = Fixture::new();
    let r = f.recorder();
    let s = r.settings_snapshot().clone();
    let (input, metric, ctx) = row(&s);
    assert_eq!(
        r.try_record_top_position_lazy(input, s.clone(), || Some((metric, ctx))),
        ObservationAdmission::Accepted
    );
    assert_eq!(
        r.try_record_top_position_lazy(input, s.clone(), || panic!("full queue materialized")),
        ObservationAdmission::Full
    );
    assert_eq!(r.status(FAMILY).depth, 1);
    assert!(!f.close());
    let c = read_observation_family(&f.root, &f.id, s.revision(), s.fingerprint(), FAMILY).unwrap();
    assert!(c.incomplete.is_some());
    f.cleanup();
}
#[test]
#[ignore = "owned native file fixture; explicit artifact/resource admission required"]
fn native_f3_unrepresentable_order_releases_reservation_and_cannot_complete() {
    let mut f = Fixture::new();
    let r = f.recorder();
    let s = r.settings_snapshot().clone();
    let (input, _, _) = row(&s);
    let calls = Cell::new(0);
    assert_eq!(
        r.try_record_top_position_lazy(input, s.clone(), || {
            calls.set(calls.get() + 1);
            None
        }),
        ObservationAdmission::Unavailable
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(r.status(FAMILY).depth, 0);
    assert_eq!(r.status(FAMILY).bytes, 0);
    assert!(!f.close());
    let c = read_observation_family(&f.root, &f.id, s.revision(), s.fingerprint(), FAMILY).unwrap();
    assert!(c.incomplete.is_some());
    assert!(c.records.is_empty());
    f.cleanup();
}
#[test]
#[ignore = "owned native file fixture; explicit artifact/resource admission required"]
fn native_f3_callback_unwind_releases_reservation_and_cannot_complete() {
    let mut f = Fixture::new();
    let r = f.recorder();
    let s = r.settings_snapshot().clone();
    let (input, _, _) = row(&s);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        r.try_record_top_position_lazy(input, s.clone(), || {
            panic!("controlled F3 materialization failure")
        })
    }));
    assert!(caught.is_err());
    assert_eq!(r.status(FAMILY).depth, 0);
    assert_eq!(r.status(FAMILY).bytes, 0);
    assert!(!f.close());
    f.cleanup();
}
#[path = "top_position_capacity_spec.rs"]
mod capacity_spec;
