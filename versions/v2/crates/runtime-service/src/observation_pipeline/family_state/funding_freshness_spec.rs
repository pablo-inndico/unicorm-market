#![cfg(test)]
use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

#[test]
fn funding_retains_its_own_lifetime_without_preserving_expired_streams_or_failures() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.funding_policy_sampler_enabled = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let general = settings.candidate().stale_after_us;
    let funding = settings
        .candidate()
        .observation_policy
        .funding_policy_stale_after_us;
    assert!(funding > general);
    let received = 1_000_000;
    let mut families = initial_families(&settings);
    for f in &mut families {
        if matches!(
            f.family,
            ObservationFamily::FundingPolicy | ObservationFamily::ReferencePrice
        ) {
            f.last_receive_time_us = received;
            f.availability = ObservationAvailability::Authoritative;
        }
    }
    refresh_freshness_for_settings(&mut families, received + general + 1, &settings);
    let policy = families
        .iter()
        .find(|f| f.family == ObservationFamily::FundingPolicy)
        .unwrap();
    assert_eq!(
        policy.availability,
        ObservationAvailability::Authoritative,
        "funding policy must outlive the streaming timeout until its configured expiry"
    );
    assert!(!policy.limitations.contains(&LimitationCode::StaleInput));
    assert_eq!(
        families
            .iter()
            .find(|f| f.family == ObservationFamily::ReferencePrice)
            .unwrap()
            .availability,
        ObservationAvailability::Stale,
        "streaming freshness must remain strict"
    );
    refresh_freshness_for_settings(&mut families, received + funding, &settings);
    assert_eq!(
        families
            .iter()
            .find(|f| f.family == ObservationFamily::FundingPolicy)
            .unwrap()
            .availability,
        ObservationAvailability::Authoritative,
        "exact expiry boundary remains inclusive"
    );
    refresh_freshness_for_settings(&mut families, received + funding + 1, &settings);
    let policy = families
        .iter_mut()
        .find(|f| f.family == ObservationFamily::FundingPolicy)
        .unwrap();
    assert_eq!(policy.availability, ObservationAvailability::Stale);
    assert!(policy.limitations.contains(&LimitationCode::StaleInput));
    policy.availability = ObservationAvailability::Unavailable;
    refresh_freshness_for_settings(&mut families, received + 1, &settings);
    assert_eq!(
        families
            .iter()
            .find(|f| f.family == ObservationFamily::FundingPolicy)
            .unwrap()
            .availability,
        ObservationAvailability::Unavailable,
        "freshness must not mask a source failure"
    );
}
