use super::LiquidationOrderSide;
use crate::{LimitationSet, ObservationAvailability, SourceIdentity};
use v2_runtime_core::{DurationMicros, QuoteAmount, QuoteAmountPerSecond, UnixMicros};

pub const LIQUIDATION_FORMULA_VERSION: u16 = 1;
pub const MAX_LIQUIDATION_SAMPLES: usize = 32_768;

/// Endpoint distance across retained received snapshots, never source uptime.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiquidationRateBasis {
    ReceivedSnapshotSpan,
}

/// An explicit outcome; refusals require runtime-owner quality handling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiquidationApplyOutcome {
    Applied,
    AppliedCapacityLoss,
    RejectedInvalid,
    RejectedIdentity,
    RejectedOrder,
    RejectedExpired,
    RejectedArithmetic,
}

/// Order side remains explicit even when both metrics share a formula.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidationSideView {
    pub side: LiquidationOrderSide,
    pub samples: usize,
    pub notional: Option<QuoteAmount>,
    pub intensity: Option<QuoteAmountPerSecond>,
    pub limitations: LimitationSet,
}

/// Fixed-size pure result; live source freshness is additionally owned by runtime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidationWindowView {
    pub formula_version: u16,
    pub rate_basis: LiquidationRateBasis,
    pub window_us: DurationMicros,
    pub assessed_at_us: UnixMicros,
    pub source: Option<SourceIdentity>,
    pub first_receive_time_us: Option<UnixMicros>,
    pub last_receive_time_us: Option<UnixMicros>,
    pub last_input_receive_time_us: Option<UnixMicros>,
    pub covered_span_us: DurationMicros,
    pub retained_samples: usize,
    pub sides: [LiquidationSideView; 2],
    pub limitations: LimitationSet,
    pub availability: ObservationAvailability,
}

/// Qualify a validated arithmetic view with applied Settings and external quality.
/// Does not read clocks, recalculate values, restore authority or mutate reducer state.
pub fn qualify_liquidation_view(
    mut view: LiquidationWindowView,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    flags: LimitationSet,
) -> LiquidationWindowView {
    use crate::LimitationCode as L;
    let recognized = LimitationSet::from_codes(flags.iter());
    if recognized != flags
        || LimitationSet::from_codes(view.limitations.iter()) != view.limitations
        || view
            .sides
            .iter()
            .any(|s| LimitationSet::from_codes(s.limitations.iter()) != s.limitations)
    {
        view.limitations.insert(L::InvalidProviderValue);
    }
    for code in recognized.iter() {
        view.limitations.insert(code);
    }
    view.limitations.insert(L::PartialProviderCoverage);
    if !settings
        .candidate()
        .observation_policy
        .forced_liquidation_bridge
    {
        view.limitations.insert(L::SourceUnavailable);
    }
    if view.source.is_some_and(|s| {
        s.settings_revision != settings.revision()
            || s.settings_fingerprint != settings.fingerprint()
            || s.pair.as_str() != settings.pair().as_str()
    }) {
        view.limitations.insert(L::InvalidProviderValue);
    }
    if let Some(last) = view.last_receive_time_us {
        if last > view.assessed_at_us {
            view.limitations.insert(L::InvalidProviderValue);
        } else if view.assessed_at_us - last > settings.candidate().liquidation_freshness_us {
            view.limitations.insert(L::StaleInput);
        }
    }
    let unavailable = view.availability == ObservationAvailability::Unavailable
        || view.limitations.iter().any(|code| {
            !matches!(
                code,
                L::PartialProviderCoverage | L::PayloadIdentityMissing | L::StaleInput
            )
        });
    view.availability = if unavailable {
        ObservationAvailability::Unavailable
    } else if view.limitations.contains(L::StaleInput) {
        ObservationAvailability::Stale
    } else {
        match view.availability {
            ObservationAvailability::Authoritative => ObservationAvailability::Partial,
            original => original,
        }
    };
    for side in &mut view.sides {
        for code in view.limitations.iter() {
            side.limitations.insert(code);
        }
        if view.availability != ObservationAvailability::Partial {
            side.notional = None;
            side.intensity = None;
        }
    }
    view
}

#[cfg(test)]
mod quality_spec {
    use super::*;
    use crate::{LimitationCode as L, liquidation::LiquidationReducer};
    use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
    fn prepared() -> (SharedSettingsSnapshot, LiquidationWindowView) {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.forced_liquidation_bridge = true;
        let settings = SettingsPort::new().apply(c).unwrap();
        let (d, mut h) = crate::liquidation_spec::fact();
        h.sample.source.settings_revision = settings.revision();
        h.sample.source.settings_fingerprint = settings.fingerprint();
        let mut r = LiquidationReducer::new(10_000_000, 4).unwrap();
        r.apply(d, h);
        (settings, r.view())
    }
    #[test]
    fn freshness_equality_is_fresh_then_stale_without_changing_activity_or_bits() {
        let (s, mut v) = prepared();
        v.assessed_at_us = 2001 + s.candidate().liquidation_freshness_us;
        let fresh = qualify_liquidation_view(v, &s, LimitationSet::default());
        assert_eq!(
            fresh.sides[1].notional.map(f64::to_bits),
            Some(98.5_f64.to_bits())
        );
        v.assessed_at_us += 1;
        let stale = qualify_liquidation_view(v, &s, LimitationSet::default());
        assert_eq!(stale.availability, ObservationAvailability::Stale);
        assert_eq!(stale.sides[1].notional, None);
        assert_eq!(stale.retained_samples, v.retained_samples);
        assert_eq!(stale.covered_span_us, v.covered_span_us);
        assert_eq!(stale.last_receive_time_us, v.last_receive_time_us);
        assert!(stale.limitations.contains(L::PartialProviderCoverage));
        assert_eq!(
            qualify_liquidation_view(stale, &s, LimitationSet::default()),
            stale
        );
    }
    #[test]
    fn disabled_loss_and_existing_failure_can_only_revoke_authority() {
        let (s, v) = prepared();
        let lost = qualify_liquidation_view(v, &s, LimitationSet::from_codes([L::AdmissionLoss]));
        assert_eq!(lost.availability, ObservationAvailability::Unavailable);
        assert!(
            lost.sides
                .iter()
                .all(|s| s.notional.is_none() && s.intensity.is_none())
        );
        assert_eq!(
            qualify_liquidation_view(lost, &s, LimitationSet::default()),
            lost
        );
        let disabled = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        assert_eq!(
            qualify_liquidation_view(v, &disabled, LimitationSet::default()).availability,
            ObservationAvailability::Unavailable
        );
        let cold = LiquidationReducer::new(100, 2).unwrap().view();
        assert_eq!(
            qualify_liquidation_view(cold, &s, LimitationSet::default()).availability,
            ObservationAvailability::Warming
        );
    }
    #[test]
    fn unknown_quality_never_restores_values_and_existing_side_failures_survive() {
        let (s, mut v) = prepared();
        v.sides[1].limitations.insert(L::ArithmeticOverflow);
        v.sides[1].notional = None;
        let qualified = qualify_liquidation_view(v, &s, LimitationSet::default());
        assert_eq!(qualified.sides[1].notional, None);
        assert!(
            qualified.sides[1]
                .limitations
                .contains(L::ArithmeticOverflow)
        );
        let bad = qualify_liquidation_view(v, &s, LimitationSet::from_bits(1 << 63));
        assert_eq!(bad.availability, ObservationAvailability::Unavailable);
        assert!(bad.limitations.contains(L::InvalidProviderValue));
        v.limitations = LimitationSet::from_bits((1 << 63) | (1 << 1));
        let bad = qualify_liquidation_view(v, &s, LimitationSet::default());
        assert_ne!(
            LimitationSet::from_codes(bad.limitations.iter()),
            bad.limitations
        );
        assert_eq!(bad.sides[0].notional, None);
    }
}
