use super::spec::{apply, fact, ready, settings};
use super::*;
use std::sync::Arc;
#[test]
fn disabled_legacy_and_v9_policies_never_accept_a_series_fact() {
    for modern in [false, true] {
        let mut c = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
        if modern {
            c.observation_policy.top_trader_position_ratio_poll_us = 2 * P;
            c.observation_policy
                .top_trader_position_ratio_stale_after_us = 3 * P;
        }
        let s = v2_runtime_core::SettingsPort::new().apply(c).unwrap();
        assert_eq!(s.schema_version(), if modern { 9 } else { 6 });
        let mut o = TopTraderPositionSeries::new(s.clone());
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
    invalid.details.long_position_fraction = 2.0;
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
    f.header.sample.source.route = crate::SourceRoute::GlobalAccountRatio;
    cases.push(f);
    let mut f = good;
    f.header.family = crate::ObservationFamily::TopTraderAccountRatio;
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
    f.details.long_position_fraction = 2.0;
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
        .top_trader_position_ratio_stale_after_us;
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
    let mut o = TopTraderPositionSeries::new(s.clone());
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
fn top_position_reads_only_its_own_enable_and_stale_policy() {
    let mut c = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    c.observation_policy.top_trader_account_ratio_sampler = true;
    c.observation_policy
        .top_trader_position_ratio_stale_after_us = 3 * P;
    let disabled = v2_runtime_core::SettingsPort::new()
        .apply(c.clone())
        .unwrap();
    let mut o = TopTraderPositionSeries::new(disabled.clone());
    assert_eq!(
        apply(&mut o, fact(&disabled, 1, 1, P, P + 1, 1.0), &disabled),
        SeriesDisposition::Rejected
    );
    c.observation_policy.global_account_ratio_sampler = false;
    c.observation_policy.top_trader_account_ratio_sampler = false;
    c.observation_policy.top_trader_position_ratio_sampler = true;
    c.observation_policy.global_account_ratio_stale_after_us = 2 * P;
    let s = v2_runtime_core::SettingsPort::new().apply(c).unwrap();
    let o = ready(&s);
    assert_eq!(o.snapshot(3 * P + 1).value, Some(3.0));
    assert_eq!(o.snapshot(4 * P + 1).reason, ChangeReason::Stale);
}

#[test]
fn independent_provider_populations_keep_separate_state_and_metric_identity() {
    let mut c = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    c.observation_policy.top_trader_account_ratio_sampler = true;
    c.observation_policy.top_trader_position_ratio_sampler = true;
    let s = v2_runtime_core::SettingsPort::new().apply(c).unwrap();
    let top = ready(&s);
    let mut global = crate::positioning::change::GlobalAccountSeries::new(s.clone());
    let initial_global = global.snapshot(2 * P + 1);
    let account = crate::positioning::top_account::change::TopTraderAccountSeries::new(s.clone());
    let initial_account = account.snapshot(2 * P + 1);
    assert_eq!(top.snapshot(2 * P + 1).value, Some(3.0));
    assert_eq!(global.snapshot(2 * P + 1), initial_global);
    assert_eq!(account.snapshot(2 * P + 1), initial_account);
    assert_eq!(
        initial_account.identity.metric,
        MetricId::TopTraderAccountRatioChange
    );
    assert_ne!(
        initial_account.identity.metric,
        top.snapshot(2 * P + 1).identity.metric
    );
    let mut f = fact(&s, 1, 1, P, P + 1, 7.0);
    f.header.family = crate::ObservationFamily::GlobalAccountRatio;
    f.header.sample.source.route = crate::SourceRoute::GlobalAccountRatio;
    let g = crate::positioning::snapshot::GlobalAccountFact {
        header: f.header,
        details: crate::positioning::GlobalAccountRatioDetails {
            long_short_ratio: 7.0,
            long_account_fraction: 0.2,
            short_account_fraction: 0.8,
            period_us: P,
            period_end_us: P,
            request_started_us: P,
            request_sequence: 1,
        },
    };
    assert_eq!(global.apply(g, &s, P + 1), SeriesDisposition::First);
    assert_eq!(
        global.snapshot(2 * P + 1).identity.metric,
        MetricId::GlobalAccountRatioChange
    );
    assert_eq!(
        top.snapshot(2 * P + 1).identity.metric,
        MetricId::TopTraderPositionRatioChange
    );
    assert_eq!(top.snapshot(2 * P + 1).value, Some(3.0));
}
