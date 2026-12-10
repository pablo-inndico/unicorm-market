#![cfg(test)]
//! One bounded native pipeline fixture; cleanup receipts precede root removal.
use super::helpers::{ProbeFactory, current, has_parquet, live, peer, scan};
use super::{
    ownership::{Owned, footprint, remember, step, verify_closed},
    *,
};
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::top_position_source::{
    factory::TopSamplerFactory, fixture::FakeFactory,
};
use std::sync::RwLock;
use v2_market_data_binance::positioning::MarketDataCredential;
use v2_market_dataset::{
    AsyncDatasetRecorder, BaseCaptureRunId, DatasetRecord, ObservationFamilyCapture,
    read_observation_family,
};
use v2_runtime_core::{
    DatasetPolicy, FileSettingsRepository, MarketEvent, SettingsCandidate, SettingsPort,
    SettingsRepository, TradeEvent,
};
#[derive(Clone, Copy)]
pub(super) enum Mode {
    Data,
    Missing,
    RejectedRotation,
}
pub(super) struct Proof {
    pub settings: v2_runtime_core::SharedSettingsSnapshot,
    pub snapshot: Arc<v2_market_observation::ObservationSnapshot>,
    pub capture: Option<ObservationFamilyCapture>,
}
pub(super) fn exercise(recording: bool, mode: Mode) -> Proof {
    let mut owned = Owned::new();
    let fake = FakeFactory::default();
    let key = ["synthetic", "f3", "native", "private", "canary"].join("-");
    let credential = MarketDataCredential::new(&key, 7).unwrap();
    assert!(!format!("{credential:?}").contains(&key));
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy = DatasetPolicy {
        enabled: recording,
        queue_capacity: 32,
        segment_rows: 8,
        retention_segments: 2,
    };
    candidate.observation_policy.companion_recording_enabled = recording;
    candidate
        .observation_policy
        .top_trader_position_ratio_sampler = true;
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.sampled_queue_capacity = 8;
    candidate.observation_policy.loss_lineage_capacity = 4;
    let mut s = port.apply(candidate).unwrap();
    let repository = FileSettingsRepository::new(owned.root.join("settings.snapshot"));
    repository.save(&s).unwrap();
    let mut base = None;
    let mut id = None;
    let mut pipeline = None;
    let mut capture = None;
    let mut receipts = Vec::new();
    let mut saved = None;
    let constructing = std::cell::Cell::new(false);
    let coverage = std::cell::Cell::new(true);
    let pending = std::cell::Cell::new(false);
    let phase = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        constructing.set(true);
        base = recording
            .then(|| AsyncDatasetRecorder::start(s.clone(), owned.root.join("base")).unwrap());
        if let Some(b) = base.as_ref() {
            let now = crate::now_us();
            b.try_record(DatasetRecord::from_attributed_market_event(
                &MarketEvent::Trade(TradeEvent {
                    symbol: s.pair().as_str().into(),
                    trade_id: 1,
                    price: 100.0,
                    quantity: 1.0,
                    exchange_time_us: now,
                    received_time_us: now,
                }),
                &s,
            ));
            b.flush().unwrap();
        }
        capture = base
            .as_ref()
            .map(|b| CaptureFixture::new(&s, Arc::new(RwLock::new(b.status()))));
        id = base
            .as_ref()
            .map(|b| BaseCaptureRunId::new(b.status().capture_run_id).unwrap());
        let factory: Arc<dyn TopSamplerFactory> = if matches!(mode, Mode::Missing) {
            Arc::new(super::super::top_position_source::factory::BinanceTopFactory::default())
        } else {
            Arc::new(ProbeFactory {
                fake: fake.clone(),
                credential,
            })
        };
        pipeline = Some(ObservationPipeline::with_top_position_recording_root(
            owned.root.join("companion"),
            capture.as_ref().map(CaptureFixture::link),
            factory,
        ));
        constructing.set(false);
        let p = pipeline.as_ref().unwrap();
        current(p, &s, &mut receipts, &coverage, &pending);
        if recording {
            live(p, &s, || {
                p.cache.try_snapshot().is_some_and(|v| {
                    v.families
                        .iter()
                        .find(|f| f.family == F::TopTraderPositionRatio)
                        .is_some_and(|f| f.telemetry.recorder_available)
                })
            });
        }
        p.observe_capture(true);
        live(p, &s, || p.maintain_positioning(s.clone()));
        if matches!(mode, Mode::Missing) {
            live(p, &s, || {
                p.cache.try_snapshot().is_some_and(|v|v.top_position.as_ref().is_some_and(|p|p.raw.quality.is_some_and(|q|q.details.kind==v2_market_observation::positioning::top_position::quality::TopTraderPositionQualityKind::MissingCredential)))
            });
        } else {
            live(p, &s, || fake.counters().0 == 1);
            assert!(fake.shares_settings(&s));
            let now = crate::now_us();
            let end = now - 50;
            fake.emit_period(now, end - 300_000_000, 1.0).unwrap();
            live(p, &s, || {
                p.cache.try_snapshot().is_some_and(|v| {
                    v.top_position
                        .as_ref()
                        .is_some_and(|p| p.raw.reported_receipts == 1)
                })
            });
            fake.emit_period(crate::now_us(), end, 4.0).unwrap();
            live(p, &s, || {
                p.cache.try_snapshot().is_some_and(|v| {
                    v.top_position
                        .as_ref()
                        .is_some_and(|p| p.change.series.value == Some(3.0))
                })
            });
            if matches!(mode, Mode::RejectedRotation) {
                fake.reject_access();
                live(p, &s, || {
                    p.cache.try_snapshot().is_some_and(|v| {
                        v.top_position.as_ref().is_some_and(|p| {
                            p.access_blocked
                                && p.access_origin.is_some()
                                && p.change.series.value.is_none()
                        })
                    })
                });
                let original = p
                    .cache
                    .try_snapshot()
                    .unwrap()
                    .top_position
                    .as_ref()
                    .unwrap()
                    .access_origin;
                let mut next = s.candidate().clone();
                next.leverage += 1.0;
                s = port.apply(next).unwrap();
                repository.save(&s).unwrap();
                current(p, &s, &mut receipts, &coverage, &pending);
                p.observe_capture(false);
                p.observe_capture(true);
                live(p, &s, || p.maintain_positioning(s.clone()));
                live(p, &s, || {
                    p.cache.try_snapshot().is_some_and(|v| {
                        v.settings_revision == s.revision()
                            && v.top_position.as_ref().is_some_and(|p| {
                                p.access_origin == original
                                    && p.access_blocked
                                    && p.raw.quality.is_some()
                            })
                    })
                });
                assert_eq!(fake.counters().0, 1);
            }
        }
        peer(p, &s);
        let snapshot = p.cache.try_snapshot().unwrap();
        let wire = status::encode_operator_appendix(&snapshot, None, 65536)
            .expect("missing actual appendix");
        assert!(!format!("{snapshot:?}").contains(&key));
        assert!(!wire.contains(&key));
        let payload = wire.rsplit(':').next().unwrap();
        let body = String::from_utf8(
            (0..payload.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&payload[i..i + 2], 16).unwrap())
                .collect(),
        )
        .unwrap();
        assert!(!body.contains(&key));
        assert!(body.contains(";tp1,1,"));
        saved = Some(snapshot);
        if !recording && matches!(mode, Mode::Data) {
            let old = saved
                .as_ref()
                .unwrap()
                .top_position
                .as_ref()
                .unwrap()
                .raw
                .source_generation;
            p.observe_capture(false);
            live(p, &s, || fake.counters().1 == 1);
            live(p, &s, || {
                p.cache.try_snapshot().is_some_and(|v| {
                    v.top_position.as_ref().is_some_and(|p| {
                        p.raw.availability != A::Authoritative && p.change.series.value.is_none()
                    })
                })
            });
            assert!(
                fake.emit(crate::now_us(), 8.0).is_err(),
                "retired epoch accepted a new request"
            );
            p.observe_capture(true);
            live(p, &s, || p.maintain_positioning(s.clone()));
            live(p, &s, || fake.counters().0 == 2);
            assert!(fake.shares_settings(&s));
            fake.emit(crate::now_us(), 8.0).unwrap();
            live(p, &s, || {
                p.cache.try_snapshot().is_some_and(|v| {
                    v.top_position.as_ref().is_some_and(|p| {
                        p.raw.source_generation > old
                            && p.raw
                                .latest
                                .is_some_and(|f| f.details.long_short_ratio == 8.0)
                    })
                })
            });
        }
        if !recording {
            assert!(!owned.root.join("base").exists() && !owned.root.join("companion").exists());
        }
    }));
    let mut errors = Vec::new();
    let mut closed = !constructing.get() && coverage.get() && !pending.get();
    if let Some(p) = pipeline.take() {
        closed &= matches!(
            remember(&p, &mut receipts),
            super::ownership::Coverage::Observed | super::ownership::Coverage::Absent
        );
        closed &= step(&mut errors, "F3 source join", || {
            p.observe_capture(false);
            assert!(p.top_position_supervisor.stop_complete_for_test());
            assert!(p.top_account_supervisor.stop_complete_for_test());
        })
        .is_some();
        closed &= step(&mut errors, "pipeline drop", || drop(p)).is_some();
        closed &= step(&mut errors, "owner/child native joins", || {
            verify_closed(&receipts)
        })
        .is_some();
    }
    if let Some(b) = base.as_ref() {
        let _ = step(&mut errors, "base flush", || b.flush().unwrap());
    }
    closed &= step(&mut errors, "base writer join", || drop(base.take())).is_some();
    let mut capture = None;
    if closed {
        owned.confirm_closed();
        let checked = step(&mut errors, "bounded storage and secret exclusion", || {
            let (bytes, files) = footprint(&owned.root);
            assert!(bytes <= 2 * 1024 * 1024 && files <= 64);
            scan(&owned.root, &key);
            if recording {
                assert!(has_parquet(&owned.root));
                if phase.is_ok() {
                    capture = Some(
                        read_observation_family(
                            &owned.root.join("companion"),
                            id.as_ref().unwrap(),
                            s.revision(),
                            s.fingerprint(),
                            F::TopTraderPositionRatio,
                        )
                        .unwrap(),
                    );
                }
            }
        });
        if checked.is_some() {
            let _ = step(&mut errors, "explicit owned root removal", || {
                owned.remove()
            });
        }
    }
    assert!(
        closed && errors.is_empty(),
        "F3 fixture cleanup failed: {errors:?}"
    );
    phase.unwrap();
    Proof {
        settings: s,
        snapshot: saved.unwrap(),
        capture,
    }
}
