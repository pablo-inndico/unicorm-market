//! Select source freshness from the same complete applied Settings snapshot.
use super::*;

pub(crate) fn refresh_freshness_for_settings(
    families: &mut [FamilySnapshot],
    now_us: u64,
    settings: &SharedSettingsSnapshot,
) {
    for family in families {
        let stale_after_us = if family.family == ObservationFamily::FundingPolicy {
            settings
                .candidate()
                .observation_policy
                .funding_policy_stale_after_us
        } else {
            settings.candidate().stale_after_us
        };
        super::refresh_freshness(std::slice::from_mut(family), now_us, stale_after_us);
    }
}
