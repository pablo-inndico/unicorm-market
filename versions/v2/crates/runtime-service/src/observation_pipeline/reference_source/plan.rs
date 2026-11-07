use v2_runtime_core::SharedSettingsSnapshot;

use super::super::ingress::ObservationIngress;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReferenceFamily {
    FundingPolicy,
    ProviderBasis,
}

impl ReferenceFamily {
    #[cfg(test)]
    pub(super) const ALL: [Self; 2] = [Self::FundingPolicy, Self::ProviderBasis];
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ReferenceTransportKey {
    pub(crate) enabled: bool,
    pub(super) pair: String,
    pub(super) poll_us: u64,
    pub(super) recovery_backoff_us: u64,
}

#[derive(Clone)]
pub(crate) struct ReferencePlan {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) ingress: Option<ObservationIngress>,
}

impl ReferencePlan {
    pub(crate) fn new(
        settings: SharedSettingsSnapshot,
        ingress: Option<ObservationIngress>,
    ) -> Self {
        Self { settings, ingress }
    }

    #[cfg(test)]
    pub(crate) fn without_ingress(settings: SharedSettingsSnapshot) -> Self {
        Self::new(settings, None)
    }

    pub(crate) fn revision(&self) -> u64 {
        self.settings.revision()
    }

    pub(crate) fn fingerprint(&self) -> u64 {
        self.settings.fingerprint()
    }

    pub(crate) fn transport_key(&self, family: ReferenceFamily) -> ReferenceTransportKey {
        let candidate = self.settings.candidate();
        let policy = &candidate.observation_policy;
        let (enabled, poll_us) = match family {
            ReferenceFamily::FundingPolicy => (
                policy.funding_policy_sampler_enabled,
                policy.funding_policy_poll_us,
            ),
            ReferenceFamily::ProviderBasis => (
                policy.provider_basis_sampler_enabled,
                policy.provider_basis_poll_us,
            ),
        };
        ReferenceTransportKey {
            enabled,
            pair: self.settings.pair().as_str().to_owned(),
            poll_us,
            recovery_backoff_us: candidate.recovery_backoff_us,
        }
    }
}

#[cfg(test)]
mod tests {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};

    use super::*;

    #[test]
    fn family_transport_keys_ignore_freshness_and_unrelated_settings() {
        let port = SettingsPort::new();
        let mut first = SettingsCandidate::minimal("BTCUSDT");
        first.observation_policy.funding_policy_sampler_enabled = true;
        first.observation_policy.provider_basis_sampler_enabled = true;
        let first = ReferencePlan::without_ingress(port.apply(first).expect("first"));
        let mut second = first.settings.candidate().clone();
        second.leverage = 3.0;
        second.observation_policy.funding_policy_stale_after_us += 1;
        second.observation_policy.provider_basis_stale_after_us += 1;
        let second = ReferencePlan::without_ingress(port.apply(second).expect("second"));

        for family in ReferenceFamily::ALL {
            assert_eq!(first.transport_key(family), second.transport_key(family));
        }
    }

    #[test]
    fn cadence_changes_only_its_family_transport_key() {
        let port = SettingsPort::new();
        let mut first = SettingsCandidate::minimal("BTCUSDT");
        first.observation_policy.funding_policy_sampler_enabled = true;
        first.observation_policy.provider_basis_sampler_enabled = true;
        let first = ReferencePlan::without_ingress(port.apply(first).expect("first"));
        let mut second = first.settings.candidate().clone();
        second.observation_policy.funding_policy_poll_us += 1;
        let second = ReferencePlan::without_ingress(port.apply(second).expect("second"));

        assert_ne!(
            first.transport_key(ReferenceFamily::FundingPolicy),
            second.transport_key(ReferenceFamily::FundingPolicy)
        );
        assert_eq!(
            first.transport_key(ReferenceFamily::ProviderBasis),
            second.transport_key(ReferenceFamily::ProviderBasis)
        );
    }

    #[test]
    fn enablement_pair_and_recovery_changes_follow_the_restart_matrix() {
        let port = SettingsPort::new();
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.funding_policy_sampler_enabled = true;
        candidate.observation_policy.provider_basis_sampler_enabled = true;
        let base = ReferencePlan::without_ingress(port.apply(candidate).expect("base"));

        let mut funding_disabled = base.settings.candidate().clone();
        funding_disabled
            .observation_policy
            .funding_policy_sampler_enabled = false;
        let funding_disabled =
            ReferencePlan::without_ingress(port.apply(funding_disabled).expect("funding disabled"));
        assert_ne!(
            base.transport_key(ReferenceFamily::FundingPolicy),
            funding_disabled.transport_key(ReferenceFamily::FundingPolicy)
        );
        assert_eq!(
            base.transport_key(ReferenceFamily::ProviderBasis),
            funding_disabled.transport_key(ReferenceFamily::ProviderBasis)
        );

        let mut basis_disabled = base.settings.candidate().clone();
        basis_disabled
            .observation_policy
            .provider_basis_sampler_enabled = false;
        let basis_disabled =
            ReferencePlan::without_ingress(port.apply(basis_disabled).expect("basis disabled"));
        assert_eq!(
            base.transport_key(ReferenceFamily::FundingPolicy),
            basis_disabled.transport_key(ReferenceFamily::FundingPolicy)
        );
        assert_ne!(
            base.transport_key(ReferenceFamily::ProviderBasis),
            basis_disabled.transport_key(ReferenceFamily::ProviderBasis)
        );

        let mut basis_changed = base.settings.candidate().clone();
        basis_changed.observation_policy.provider_basis_poll_us += 1;
        let basis_changed =
            ReferencePlan::without_ingress(port.apply(basis_changed).expect("basis cadence"));
        assert_eq!(
            base.transport_key(ReferenceFamily::FundingPolicy),
            basis_changed.transport_key(ReferenceFamily::FundingPolicy)
        );
        assert_ne!(
            base.transport_key(ReferenceFamily::ProviderBasis),
            basis_changed.transport_key(ReferenceFamily::ProviderBasis)
        );

        let mut pair = SettingsCandidate::minimal("ETHUSDT");
        pair.observation_policy = base.settings.candidate().observation_policy.clone();
        pair.recovery_backoff_us = base.settings.candidate().recovery_backoff_us;
        let pair = ReferencePlan::without_ingress(port.apply(pair).expect("pair"));
        let mut recovery = base.settings.candidate().clone();
        recovery.recovery_backoff_us += 1;
        let recovery = ReferencePlan::without_ingress(port.apply(recovery).expect("recovery"));
        for family in ReferenceFamily::ALL {
            assert_ne!(base.transport_key(family), pair.transport_key(family));
            assert_ne!(base.transport_key(family), recovery.transport_key(family));
        }
    }
}
