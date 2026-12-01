//! Actual base/companion readback after the parent reaps the scenario process.
use super::{inputs, ownership};
use serde_json::Value;
use std::{fs, path::Path};
use v2_market_dataset::{
    BaseCaptureRunId, RpiDepthRecord, read_observation_family, read_rpi_depth_capture,
    verify_capture_run,
};
use v2_market_observation::{
    DataClass, ObservationFamily as F, ObservationPayload as P, RpiDepthObservation,
};

pub(super) fn wait_complete(root: &Path, capture: &str) {
    let run = root.join("base").join(capture);
    ownership::until(
        "base writer committed completion and released active marker",
        || {
            assert!(
                !run.join("run.abandoned.json").exists(),
                "base writer abandoned capture"
            );
            run.join("run.complete.json").is_file() && !run.join("run.active").exists()
        },
    );
    // Check semantics ONCE, after the existing physical commit protocol. Never
    // retry semantic failures until green; preserve the complete first reason.
    let integrity = verify_capture_run(&run);
    assert!(
        integrity.complete,
        "base semantic readiness failed: {integrity:?}"
    );
}

fn number(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap()
}
pub(super) fn verify_post_exit(root: &Path) {
    let p: Value =
        serde_json::from_slice(&fs::read(root.join("scenario-proof.json")).unwrap()).unwrap();
    assert_eq!(p["schema"], 1);
    // Parent writes this receipt only after wait()/process-group termination.
    let reap: Value =
        serde_json::from_slice(&fs::read(root.join("scenario-reaped.json")).unwrap()).unwrap();
    assert_eq!(reap["pid"], p["scenario_pid"]);
    assert_eq!(reap["exit_code"], 0);
    assert_eq!(reap["group_gone"], true);
    ownership::verify_wire(root, &p);
    let case = p["case"].as_str().unwrap();
    assert!(
        [
            "healthy",
            "missing-both",
            "missing-f2",
            "rejected-f2",
            "missing-f3",
            "rejected-f3",
            "rejected-both"
        ]
        .contains(&case)
    );
    let revision = number(&p, "revision");
    let fingerprint = number(&p, "fingerprint");
    let id = BaseCaptureRunId::new(p["capture"].as_str().unwrap()).unwrap();
    super::kernel::verify_base(&p, root, &id, revision, fingerprint);
    let phases: [Vec<u64>; 2] = std::array::from_fn(|i| {
        p["phases"][i]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect()
    });
    let sampled = p["sampled_times"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect::<Vec<_>>();
    let end = number(&p, "period_end");
    let fault = number(&p, "fault_observed_us");
    assert!(phases[1].iter().all(|t| *t >= fault) && sampled[2] >= fault);
    let families = [
        F::ExecutedTrade,
        F::ReferencePrice,
        F::CurrentOpenInterest,
        F::ForcedLiquidation,
        F::FundingPolicy,
        F::ProviderBasis,
        F::GlobalAccountRatio,
        F::TopTraderAccountRatio,
        F::TopTraderPositionRatio,
    ];
    for family in families {
        let capture =
            read_observation_family(&root.join("companion"), &id, revision, fingerprint, family)
                .unwrap();
        assert!(
            capture.incomplete.is_none()
                && capture.losses.is_empty()
                && capture.lineage_overflow == 0,
            "incomplete/lost family: {family:?}"
        );
        assert!(
            !capture.records.is_empty(),
            "missing data or quality receipt for {family:?}"
        );
        let mut facts = Vec::new();
        for row in &capture.records {
            let o = &row.observation;
            let h = o.header;
            assert_eq!(h.family, family);
            assert_eq!(
                (
                    h.sample.source.settings_revision,
                    h.sample.source.settings_fingerprint
                ),
                (revision, fingerprint)
            );
            assert!(h.sample.event_time_us <= h.sample.receive_time_us);
            if h.data_class != DataClass::QualityMetadata {
                facts.push(o);
            }
        }
        let (missing, rejected) = match family {
            F::TopTraderAccountRatio => (
                case == "missing-both" || case == "missing-f2",
                case == "rejected-both" || case == "rejected-f2",
            ),
            F::TopTraderPositionRatio => (
                case == "missing-both" || case == "missing-f3",
                case == "rejected-both" || case == "rejected-f3",
            ),
            _ => (false, false),
        };
        let sampled_family = [
            F::GlobalAccountRatio,
            F::TopTraderAccountRatio,
            F::TopTraderPositionRatio,
        ]
        .contains(&family);
        let count = if missing {
            0
        } else if sampled_family && !rejected {
            3
        } else {
            2
        };
        assert_eq!(facts.len(), count, "persisted fact count: {family:?}");
        for (i, o) in facts.into_iter().enumerate() {
            let n = i as u64 + 1;
            let expected_time = if sampled_family {
                sampled[i]
            } else {
                phases[i][match family {
                    F::ExecutedTrade => 1,
                    F::ReferencePrice => 2,
                    F::CurrentOpenInterest => 3,
                    F::ForcedLiquidation => 4,
                    _ => 5,
                }]
            };
            assert_eq!(
                o.header.sample.receive_time_us, expected_time,
                "old or changed fact clock"
            );
            macro_rules! ratio {
                ($v:expr,$long:ident,$short:ident) => {{
                    let v = $v;
                    assert_eq!(v.long_short_ratio, [1.0, 4.0, 5.0][i]);
                    assert_eq!((v.$long, v.$short), (0.6, 0.3));
                    assert_eq!(
                        v.period_end_us,
                        if i == 0 { end - 300_000_000 } else { end }
                    );
                    assert_eq!(
                        (v.request_started_us, v.request_sequence, v.period_us),
                        (sampled[i] - 1, n, 300_000_000)
                    );
                }};
            }
            match o.payload {
                P::GlobalAccountRatioDetails(v) => {
                    ratio!(v, long_account_fraction, short_account_fraction)
                }
                P::TopTraderAccountRatioDetails(v) => {
                    ratio!(v, long_account_fraction, short_account_fraction)
                }
                P::TopTraderPositionRatioDetails(v) => {
                    ratio!(v, long_position_fraction, short_position_fraction)
                }
                P::ExecutedTradeRpi {
                    price,
                    total_quantity,
                    non_rpi_quantity,
                    buyer_is_maker,
                    ..
                } => assert_eq!(
                    (price, total_quantity, non_rpi_quantity, buyer_is_maker),
                    (20_001.0, 2.0, Some(1.5), false)
                ),
                P::ReferencePrice {
                    mark_price,
                    index_price,
                    funding_rate,
                    ..
                } => assert_eq!(
                    (mark_price, index_price, funding_rate),
                    (20_002.0, Some(20_000.0), Some(0.0001))
                ),
                P::CurrentOpenInterest {
                    open_interest_base, ..
                } => assert_eq!(open_interest_base, 100.0 + n as f64),
                P::ForcedLiquidationDetails(v) => {
                    assert!(v.is_valid());
                    assert_eq!(
                        (
                            v.order_price,
                            v.average_price,
                            v.original_quantity,
                            v.last_filled_quantity,
                            v.filled_quantity
                        ),
                        (20_000.0, 20_000.0, 1.0, 1.0, 1.0)
                    );
                }
                P::FundingPolicy {
                    adjusted_rate_cap,
                    adjusted_rate_floor,
                    funding_interval_hours,
                } => assert_eq!(
                    (
                        adjusted_rate_cap,
                        adjusted_rate_floor,
                        funding_interval_hours
                    ),
                    (0.0075, -0.0075, 8)
                ),
                P::ProviderBasis {
                    index_price,
                    futures_price,
                    absolute_basis,
                    basis_rate,
                    ..
                } => assert_eq!(
                    (index_price, futures_price, absolute_basis, basis_rate),
                    (20_000.0, 20_000.0 + n as f64, n as f64, n as f64 / 20_000.0)
                ),
                _ => panic!("unexpected persisted provider payload: {:?}", o.payload),
            }
        }
    }
    let rpi = read_rpi_depth_capture(&root.join("companion"), &id, revision, fingerprint).unwrap();
    assert!(rpi.losses.is_empty() && rpi.lineage_overflow == 0 && !rpi.retention_truncated);
    let observations = rpi
        .records
        .iter()
        .filter_map(|r| {
            if let RpiDepthRecord::Observation(v) = r {
                Some(v)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(observations.len(), 2);
    let RpiDepthObservation::Snapshot(first) = observations[0] else {
        panic!("RPI snapshot missing")
    };
    let (bids, asks) = inputs::levels(10);
    assert_eq!((&*first.bids, &*first.asks), (&*bids, &*asks));
    assert_eq!(first.admission_time_us, phases[0][5]);
    let RpiDepthObservation::Delta(last) = observations[1] else {
        panic!("post-fault RPI delta missing")
    };
    assert_eq!(
        (
            last.apply_ordinal,
            last.admission_time_us,
            last.final_update_id
        ),
        (1, phases[1][5], 101)
    );
    assert_eq!(&*last.bids, &[inputs::level(200_010, "3.000")]);
    if case != "healthy" {
        let baseline = std::path::PathBuf::from(
            std::env::var_os("V2_JOINT_BASELINE_PROOF").expect("healthy baseline proof required"),
        );
        let b: Value = serde_json::from_slice(&fs::read(baseline).unwrap()).unwrap();
        assert_eq!(b["case"], "healthy");
        assert_eq!(
            p["stable"], b["stable"],
            "credential fault changed unrelated public semantics"
        );
    }
    ownership::footprint(root);
    println!(
        "JOINT_POST_EXIT {case} base_inputs=13 evidence_rows=13 public_and_sampled_facts_exact=true normal_rpi_l1000=true baseline_equal=true"
    );
}
