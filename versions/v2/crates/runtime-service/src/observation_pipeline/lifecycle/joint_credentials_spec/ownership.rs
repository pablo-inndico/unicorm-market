//! Bounded process-owned fixture capabilities; no production lifecycle changes.
use crate::observation_pipeline::{
    ObservationPipeline,
    completion::{JoinDisposition, JoinReceipt, OwnerCompletion},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) fn root() -> PathBuf {
    let root = PathBuf::from(
        std::env::var_os("V2_JOINT_PROOF_ROOT").expect("parent-owned proof root required"),
    );
    assert!(root.is_absolute() && root.is_dir() && !root.is_symlink());
    assert_eq!(
        PathBuf::from(std::env::var_os("V2_DATASET_PATH").unwrap()),
        root.join("base")
    );
    root
}
#[track_caller]
pub(super) fn until(label: &str, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(Instant::now() < end, "joint fixture deadline: {label}");
        std::thread::sleep(Duration::from_micros(100));
    }
}
pub(super) struct Receipts {
    parent: Arc<JoinReceipt>,
    child: Arc<JoinReceipt>,
    completion: Arc<OwnerCompletion>,
}
impl Receipts {
    pub(super) fn retain(pipeline: &ObservationPipeline) -> Self {
        let current = pipeline.active.read().unwrap();
        let active = current.as_ref().unwrap().active.as_ref().unwrap();
        Self {
            parent: active.actor.receipt().clone(),
            child: active.child.receipt().clone(),
            completion: active.completion.clone(),
        }
    }
    pub(super) fn verify(&self) {
        until("observation owner and recorder child actual joins", || {
            self.completion.finished()
                && self.parent.read().is_some()
                && self.child.read().is_some()
        });
        for outcome in [
            self.parent.read().unwrap(),
            self.child.read().unwrap(),
            self.completion.read().unwrap(),
        ] {
            let JoinDisposition::Joined(exit) = outcome else {
                panic!("expected an actually spawned and joined fixture actor")
            };
            assert!(exit.cleanup_complete());
            assert!(
                exit.result().is_ok(),
                "joined actor reported failed cleanup"
            );
        }
    }
}
pub(super) fn files(root: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if !root.exists() {
        return paths;
    }
    for entry in std::fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        assert!(
            !entry.file_type().unwrap().is_symlink(),
            "fixture symlink refused"
        );
        if entry.file_type().unwrap().is_dir() {
            paths.extend(files(&entry.path()));
        } else {
            paths.push(entry.path());
        }
    }
    paths.sort();
    paths
}
pub(super) fn footprint(root: &Path) {
    let paths = files(root);
    let bytes: u64 = paths.iter().map(|p| p.metadata().unwrap().len()).sum();
    assert!(
        bytes <= 16 * 1024 * 1024,
        "joint capture exceeded 16 MiB: {bytes}"
    );
    assert!(paths.len() <= 512, "joint capture exceeded 512 files");
    println!("JOINT_DISK bytes={bytes} files={}", paths.len());
}

fn unhex(text: &str) -> String {
    assert!(text.len().is_multiple_of(2));
    String::from_utf8(
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect(),
    )
    .unwrap()
}
fn columns<'a>(text: &'a str, tag: &str) -> Vec<&'a str> {
    let found = text
        .split(';')
        .filter(|s| s.split(',').next() == Some(tag))
        .collect::<Vec<_>>();
    assert_eq!(
        found.len(),
        1,
        "missing or duplicate operator section {tag}"
    );
    found[0].split(',').collect()
}
fn n(fields: &[&str], index: usize) -> u64 {
    fields[index].split('.').next().unwrap().parse().unwrap()
}
/// Independent CSV/value oracles for the ACTUAL complete published wire.
pub(super) fn verify_wire(root: &Path, p: &serde_json::Value) {
    let o = v2_runtime_core::decode_operator_snapshot(
        &std::fs::read_to_string(root.join("operator-wire.txt")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        (o.canonical_revision, o.ticks, o.market_last_sequence),
        (13, 13, 103)
    );
    assert_eq!(
        (
            o.retained_bid_levels,
            o.retained_ask_levels,
            o.canonical_depth_limit
        ),
        (1000, 1000, 1000)
    );
    assert_eq!(o.market_checksum, p["stable"]["checksum"].as_u64().unwrap());
    assert_eq!(o.market_visual.last_trade_price, Some(20_001.0));
    assert_eq!(
        (o.market_visual.bids.len(), o.market_visual.asks.len()),
        (20, 20)
    );
    let appendix = o.observation_appendix.unwrap();
    let framing = appendix.split(':').collect::<Vec<_>>();
    assert_eq!(framing.len(), 3);
    assert_eq!(framing[0], "obs1");
    let text = unhex(framing[2]);
    assert_eq!(text.len(), framing[1].parse::<usize>().unwrap());
    let header = text
        .split(';')
        .next()
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    let revision = p["revision"].as_u64().unwrap();
    let fingerprint = p["fingerprint"].as_u64().unwrap();
    assert_eq!((n(&header, 2), n(&header, 3)), (revision, fingerprint));
    for tag in ["ga1", "gc1", "ta1", "tp1", "r2", "oi1", "liq1"] {
        let c = columns(&text, tag);
        let shift = usize::from(tag != "r2");
        assert_eq!(
            (n(&c, 1 + shift), n(&c, 2 + shift)),
            (revision, fingerprint),
            "operator provenance: {tag}"
        );
    }
    for fact in p["stable"]["public_counts"].as_array().unwrap() {
        let code = fact[0].as_u64().unwrap();
        let rows = text
            .split(';')
            .filter(|s| s.starts_with("f,"))
            .map(|s| s.split(',').collect::<Vec<_>>())
            .filter(|v| n(v, 1) == code)
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1);
        let c = &rows[0];
        assert_eq!(
            (n(c, 4), n(c, 5), n(c, 7)),
            (fact[1].as_u64().unwrap(), 0, fact[3].as_u64().unwrap())
        );
        assert!(n(c, 6) >= p["fault_observed_us"].as_u64().unwrap());
    }
    let sample = p["sampled_times"][2].as_u64().unwrap();
    let end = p["period_end"].as_u64().unwrap();
    let ga = columns(&text, "ga1");
    assert_eq!(
        (n(&ga, 7), n(&ga, 8), n(&ga, 9), n(&ga, 16)),
        (3, 2, 2, 5.0_f64.to_bits())
    );
    assert_eq!((n(&ga, 20), n(&ga, 21), n(&ga, 23)), (end, sample, 3));
    assert_eq!(
        (n(&ga, 11), n(&ga, 12)),
        (n(&ga, 4) - end, n(&ga, 4) - sample)
    );
    let gc = columns(&text, "gc1");
    assert_eq!(
        (n(&gc, 10), n(&gc, 11), n(&gc, 14), n(&gc, 15)),
        (300_000_000, 2, 1, 4.0_f64.to_bits())
    );
    let case = p["case"].as_str().unwrap();
    for (tag, family) in [("ta1", "f2"), ("tp1", "f3")] {
        let c = columns(&text, tag);
        let missing = case == "missing-both" || case == format!("missing-{family}");
        let rejected = case == "rejected-both" || case == format!("rejected-{family}");
        assert_eq!(
            n(&c, 22),
            if missing {
                0
            } else if rejected {
                2
            } else {
                3
            }
        );
        if missing || rejected {
            assert_ne!(n(&c, 6), 2);
            assert_eq!(n(&c, 26), 0);
        } else {
            assert_eq!(
                (n(&c, 6), n(&c, 10), n(&c, 16), n(&c, 27)),
                (2, 5.0_f64.to_bits(), sample, 4.0_f64.to_bits())
            );
        }
        if missing {
            assert_eq!((n(&c, 9), n(&c, 21)), (0, 25));
        }
        if rejected {
            assert_eq!((n(&c, 36), n(&c, 37)), (1, 1));
        }
    }
    let rpi = columns(&text, "r2");
    assert_eq!(
        (
            n(&rpi, 7),
            n(&rpi, 8),
            n(&rpi, 9),
            n(&rpi, 23),
            n(&rpi, 24),
            n(&rpi, 25)
        ),
        (1, 1000, 1000, 101, 1, 1)
    );
    let oi = columns(&text, "oi1");
    assert_eq!(
        (n(&oi, 4), n(&oi, 5), n(&oi, 8)),
        (1, 102.0_f64.to_bits(), p["phases"][1][3].as_u64().unwrap())
    );
    let liq = columns(&text, "liq1");
    assert_eq!((n(&liq, 16), n(&liq, 17)), (2, 3));
    let reference = columns(&text, "ref1");
    let body = unhex(reference[2]);
    assert_eq!(body.len(), n(&reference, 1) as usize);
    for (kind, bits) in [
        (1, 20_002.0_f64.to_bits()),
        (2, 20_000.0_f64.to_bits()),
        (4, 0.0001_f64.to_bits()),
        (5, 0.0075_f64.to_bits()),
        (6, 0.0001_f64.to_bits()),
    ] {
        let rows = body
            .split(';')
            .filter(|s| s.starts_with("p,"))
            .map(|s| s.split(',').collect::<Vec<_>>())
            .filter(|v| n(v, 1) == kind)
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (n(&rows[0], 4), n(&rows[0], 5), n(&rows[0], 6)),
            (1, 1, bits)
        );
        assert_eq!(rows[0][rows[0].len() - 7], "BTCUSDT");
        assert_eq!(
            n(&rows[0], rows[0].len() - 1),
            p["phases"][1][if kind <= 4 { 2 } else { 5 }]
                .as_u64()
                .unwrap()
        );
    }
    println!("JOINT_OPERATOR actual_wire_families_values_clocks_and_settings_verified=true");
}
