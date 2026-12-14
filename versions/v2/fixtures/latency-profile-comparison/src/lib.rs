//! External diagnostics only; no runtime worker, source or predictive authority.
use serde_json::{Value, json};
use v2_runtime_core::*;
pub const SECONDS: u64 = 120;
pub const MAX_SAMPLES: usize = 150;
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ROW_BYTES: usize = 8192;
pub const FINGERPRINT: u64 = 9_736_351_449_346_336_694;

pub fn check_settings(s: &SharedSettingsSnapshot) -> Result<(), &'static str> {
    if s.revision() != 1 || s.fingerprint() != FINGERPRINT {
        return Err("SETTINGS_CHANGED");
    }
    if s.candidate().dataset_policy.enabled
        || s.candidate().observation_policy.companion_recording_enabled
    {
        return Err("RECORDING_ENABLED");
    }
    Ok(())
}

pub fn check_snapshot(s: &OperatorSnapshot, expected: &SharedSettingsSnapshot) -> bool {
    same_identity(
        s.applied_revision,
        s.applied_fingerprint,
        &s.applied_pair,
        s.operation_horizon_us,
        expected,
    )
}
fn same_identity(
    revision: Option<u64>,
    fingerprint: Option<u64>,
    pair: &str,
    horizon: u64,
    expected: &SharedSettingsSnapshot,
) -> bool {
    revision == Some(expected.revision())
        && fingerprint == Some(expected.fingerprint())
        && pair == expected.pair().as_str()
        && horizon == expected.candidate().operation_horizon_us
}

pub fn distribution(d: LatencyDistribution) -> Value {
    json!({"current_us":d.current_us,"p50_us":d.p50_us,"p95_us":d.p95_us,
        "p99_us":d.p99_us,"max_us":d.max_us,"count":d.count,"capacity":d.capacity,
        "readiness":d.readiness.as_str(),"rejected_samples":d.rejected_samples})
}

pub fn queue(q: QueueSnapshot) -> Value {
    json!({"depth":q.depth,"capacity":q.capacity,"drops":q.drops,
        "coalesced":q.coalesced,"high_water_mark":q.high_water_mark,"oldest_age_us":q.oldest_age_us})
}

/// Bound retained rows before admission; temporary decode ownership is separate.
pub fn pack_row(row: Value) -> Result<Box<str>, &'static str> {
    let row = serde_json::to_string(&row).map_err(|_| "ROW_ENCODE")?;
    if row.len() > MAX_ROW_BYTES { return Err("ROW_BUDGET"); }
    Ok(row.into_boxed_str())
}

/// Fixed run-wide rank summary for the local synthetic call spans only.
pub fn local_summary(mut spans_ns: Vec<u64>) -> Value {
    spans_ns.sort_unstable();
    if spans_ns.is_empty() {
        return json!({"count":0});
    }
    let p = |n: usize| spans_ns[((spans_ns.len() - 1) * n).div_ceil(100)];
    json!({"count":spans_ns.len(),"p50_ns":p(50),"p95_ns":p(95),
        "p99_ns":p(99),"max_ns":spans_ns.last()})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_summary_uses_actual_spans_not_percentile_of_percentiles() {
        assert_eq!(local_summary(vec![]), json!({"count":0}));
        let d = local_summary((1..=100).rev().collect());
        assert_eq!(d["count"], 100);
        assert_eq!(d["p95_ns"], 96);
        assert_eq!(d["max_ns"], 100);
    }
    #[test]
    fn clock_skew_remains_missing_not_zero() {
        let d = distribution(LatencyDistribution {
            readiness: LatencyReadiness::ClockSkew,
            rejected_samples: 1,
            ..LatencyDistribution::default()
        });
        assert!(d["current_us"].is_null());
        assert_eq!(d["readiness"], "CLOCK_SKEW");
        assert_eq!(d["rejected_samples"], 1);
    }
    #[test]
    fn existing_full_settings_identity_is_mandatory() {
        let s = SettingsPort::new()
            .restore(&FileSettingsRepository::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
            )))
            .unwrap()
            .unwrap();
        check_settings(&s).unwrap();
        let matches = |r, f, p, h| same_identity(r, f, p, h, &s);
        assert!(matches(Some(1), Some(FINGERPRINT), "BTCUSDT", 600_000_000));
        assert!(!matches(Some(1), Some(0), "BTCUSDT", 600_000_000));
        assert!(!matches(Some(1), Some(FINGERPRINT), "BTCUSDT", 600_000_001));
        assert!(!matches(None, Some(FINGERPRINT), "BTCUSDT", 600_000_000));
        assert!(!matches(Some(1), Some(FINGERPRINT), "ETHUSDT", 600_000_000));
    }
}
