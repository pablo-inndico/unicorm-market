use super::spec::{apply, fact, ready, settings};
use super::*;
use std::sync::Arc;
#[test]
fn disabled_legacy_and_v9_policies_never_accept_a_series_fact() {
    for modern in [false, true] {
        let mut c = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
        if modern {
            c.observation_policy.global_account_ratio_poll_us = 2 * P;
            c.observation_policy.global_account_ratio_stale_after_us = 3 * P;
        }
        let s = v2_runtime_core::SettingsPort::new().apply(c).unwrap();
        assert_eq!(s.schema_version(), if modern { 9 } else { 6 });
        let mut o = GlobalAccountSeries::new(s.clone());
        let before = o.snapshot(P + 1);
        assert_eq!(
            apply(&mut o, fact(&s, 1, 1, P, P + 1, 2.0), &s),
            SeriesDisposition::Rejected
        );
        assert_eq!(o.snapshot(P + 1), before);
    }
}
#[test]
fn invalid_higher_generation_cannot_clear_existing_exhaustion() {
    let s = settings();
    let mut o = ready(&s);
    o.exhausted = true;
    let before = o.snapshot(2 * P + 2);
    let mut invalid = fact(&s, 2, 1, 2 * P, 2 * P + 2, 2.0);
    invalid.details.long_account_fraction = 2.0;
    assert_eq!(apply(&mut o, invalid, &s), SeriesDisposition::Rejected);
    assert_eq!(o.snapshot(2 * P + 2), before);
    assert_eq!(
        apply(&mut o, fact(&s, 1, 3, 2 * P, 2 * P + 2, 2.0), &s),
        SeriesDisposition::Exhausted
    );
}
#[test]
fn strictly_lower_same_generation_request_is_refused_without_series_mutation() {
    let s = settings();
    let mut o = ready(&s);
    let before = o.snapshot(2 * P + 2);
    assert_eq!(
        apply(&mut o, fact(&s, 1, 1, 2 * P, 2 * P + 2, 8.0), &s),
        SeriesDisposition::Rejected
    );
    assert_eq!(o.snapshot(2 * P + 2), before);
}
#[test]
fn foreign_allocation_identity_population_period_and_future_input_do_not_mutate() {
    let s = settings();
    let mut o = ready(&s);
    let now = 2 * P + 2;
    let before = o.snapshot(now);
    let clone = Arc::new((*s).clone());
    let good = fact(&s, 1, 3, 2 * P, now, 5.0);
    assert_eq!(o.apply(good, &clone, now), SeriesDisposition::Rejected);
    let mut cases = vec![];
    let mut f = good;
    f.header.sample.source.settings_revision += 1;
    cases.push(f);
    let mut f = good;
    f.header.sample.source.settings_fingerprint ^= 1;
    cases.push(f);
    let mut f = good;
    f.header.sample.source.route = crate::SourceRoute::TopTraderAccountRatio;
    cases.push(f);
    let mut f = good;
    f.header.sample.source.pair = crate::PairIdentity::new("ETHUSDT").unwrap();
    cases.push(f);
    let mut f = good;
    f.details.period_us = P * 2;
    cases.push(f);
    let mut f = good;
    f.details.long_short_ratio = f64::NAN;
    cases.push(f);
    let mut f = good;
    f.header.sample.source.source_generation = 2;
    f.details.long_account_fraction = 2.0;
    cases.push(f);
    for f in cases {
        assert_eq!(o.apply(f, &s, now), SeriesDisposition::Rejected);
        assert_eq!(o.snapshot(now), before);
    }
    assert_eq!(o.apply(good, &s, now - 1), SeriesDisposition::Rejected);
    assert_eq!(o.snapshot(now), before);
}
#[test]
fn generations_reset_ordering_but_retired_generations_and_requests_are_refused() {
    let s = settings();
    let mut o = ready(&s);
    let now = 2 * P + 2;
    assert_eq!(
        apply(&mut o, fact(&s, 2, 1, 2 * P, now, 2.0), &s),
        SeriesDisposition::First
    );
    let out = o.snapshot(now);
    assert_eq!(out.source_generation, 2);
    assert_eq!(out.distinct_periods, 1);
    assert!(out.value.is_none());
    assert_eq!(
        apply(&mut o, fact(&s, 1, 99, 2 * P, now, 8.0), &s),
        SeriesDisposition::Rejected
    );
    assert_eq!(
        apply(&mut o, fact(&s, 2, 1, 2 * P, now, 8.0), &s),
        SeriesDisposition::Rejected
    );
    assert_eq!(o.snapshot(now), out);
    assert_eq!(
        o.apply(fact(&s, 2, 2, 2 * P, now - 1, 8.0), &s, now - 1),
        SeriesDisposition::Rejected
    );
}
#[test]
fn provider_ages_not_confirmation_clocks_control_readiness() {
    let s = settings();
    let mut o = ready(&s);
    let max = s
        .candidate()
        .observation_policy
        .global_account_ratio_stale_after_us;
    let now = P + max + 1;
    assert_eq!(
        apply(&mut o, fact(&s, 1, 3, 2 * P, now, 4.0), &s),
        SeriesDisposition::Confirmed
    );
    let out = o.snapshot(now);
    assert_eq!((out.reason, out.value), (ChangeReason::Stale, None));
    assert_eq!(o.snapshot(now - 1).reason, ChangeReason::ClockRegression);
    assert_eq!(o.snapshot(now - 1).value, None);
}
#[test]
fn finite_inputs_with_overflowing_relative_change_never_publish_infinity() {
    let s = settings();
    let mut o = GlobalAccountSeries::new(s.clone());
    apply(&mut o, fact(&s, 1, 1, P, P + 1, f64::MIN_POSITIVE), &s);
    apply(&mut o, fact(&s, 1, 2, 2 * P, 2 * P + 1, f64::MAX), &s);
    let out = o.snapshot(2 * P + 1);
    assert_eq!(
        (out.reason, out.value),
        (ChangeReason::ArithmeticOverflow, None)
    );
}
#[test]
fn checked_revision_and_period_exhaustion_are_sticky_until_a_valid_new_generation() {
    for previous in [false, true] {
        let s = settings();
        let mut o = ready(&s);
        if previous {
            o.previous.as_mut().unwrap().revision = u64::MAX;
        } else {
            o.current.as_mut().unwrap().revision = u64::MAX;
        }
        let before = o.snapshot(2 * P + 1);
        let end = if previous { P } else { 2 * P };
        assert_eq!(
            apply(&mut o, fact(&s, 1, 3, end, 2 * P + 2, 2.0), &s),
            SeriesDisposition::Exhausted
        );
        let out = o.snapshot(2 * P + 2);
        assert_eq!(out.reason, ChangeReason::Exhausted);
        assert_eq!(
            (out.previous, out.current, out.distinct_periods),
            (before.previous, before.current, before.distinct_periods)
        );
        assert!(out.value.is_none());
        assert_eq!(
            apply(&mut o, fact(&s, 1, 4, 3 * P, 3 * P + 1, 4.0), &s),
            SeriesDisposition::Exhausted
        );
        assert_eq!(
            apply(&mut o, fact(&s, 2, 1, 3 * P, 3 * P + 2, 4.0), &s),
            SeriesDisposition::First
        );
        assert_eq!(o.snapshot(3 * P + 2).distinct_periods, 1);
    }
    let s = settings();
    let mut o = ready(&s);
    o.periods = u64::MAX;
    let before = o.snapshot(2 * P + 1);
    assert_eq!(
        apply(&mut o, fact(&s, 1, 3, 3 * P, 3 * P + 1, 2.0), &s),
        SeriesDisposition::Exhausted
    );
    let out = o.snapshot(3 * P + 1);
    assert!(out.value.is_none());
    assert_eq!(out.current, before.current);
}

#[test]
#[ignore = "owned Settings file fixture; requires exact native execution admission"]
fn native_legacy_policy_refuses_series_input() {
    use v2_runtime_core::SettingsRepository;
    struct Owned(std::path::PathBuf);
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root = std::env::temp_dir().join(format!(
        "v2-ratio-legacy-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros()
    ));
    std::fs::create_dir(&root).unwrap();
    let owned = Owned(root);
    const V7: &str = "V2|7|41|16820635074682633096|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536";
    const V8: &str = "V2|8|41|15153840973191529071|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536|0|1|300000000|900000000|30000000|600000000";
    assert!(V7.len() + V8.len() <= 2048);
    for (schema, literal) in [(7, V7), (8, V8)] {
        let path = owned.0.join(format!("settings{schema}.snapshot"));
        std::fs::write(&path, literal).unwrap();
        let repo = v2_runtime_core::FileSettingsRepository::new(path);
        let s = Arc::new(repo.load_latest().unwrap().unwrap());
        assert_eq!(s.schema_version(), schema);
        assert!(
            s.candidate()
                .observation_policy
                .global_account_ratio_sampler
        );
        let f = fact(&s, 1, 1, P, P + 1, 2.0);
        assert!(f.details.matches_header(&f.header));
        let mut o = GlobalAccountSeries::new(s.clone());
        assert!(Arc::ptr_eq(o.settings_snapshot(), &s));
        let before = o.snapshot(P + 1);
        assert_eq!(apply(&mut o, f, &s), SeriesDisposition::Rejected);
        assert_eq!(o.snapshot(P + 1), before);
        assert_eq!(
            std::fs::read_to_string(repo_path(&owned.0, schema)).unwrap(),
            literal
        );
    }
    assert_eq!(std::fs::read_dir(&owned.0).unwrap().count(), 2);
    fn repo_path(root: &std::path::Path, schema: u32) -> std::path::PathBuf {
        root.join(format!("settings{schema}.snapshot"))
    }
}
