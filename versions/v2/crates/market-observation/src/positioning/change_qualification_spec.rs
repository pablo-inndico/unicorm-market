use super::*;
use crate::positioning::{
    GLOBAL_ACCOUNT_PERIOD_US as P,
    state::change_spec::{fact, ready, settings},
};
fn numerical(s: &v2_runtime_core::SharedSettingsSnapshot) -> GlobalAccountChangeSnapshot {
    let mut owner = crate::positioning::change::GlobalAccountSeries::new(s.clone());
    for item in [
        fact(s, 1, 1, P, P + 1, 1.0),
        fact(s, 1, 2, 2 * P, 2 * P + 1, 4.0),
    ] {
        let crate::ObservationPayload::GlobalAccountRatioDetails(details) = item.payload else {
            unreachable!()
        };
        owner.apply(
            crate::positioning::snapshot::GlobalAccountFact {
                header: item.header,
                details,
            },
            s,
            item.header.sample.receive_time_us,
        );
    }
    owner.snapshot(2 * P + 1)
}
#[test]
fn qualifier_exposes_value_only_with_coherent_source_authority() {
    let s = settings();
    let o = ready(&s);
    let raw = o.snapshot(2 * P + 1).unwrap();
    let series = numerical(&s);
    let out = qualify(series, &raw, Some(2));
    assert_eq!(out.series.value, Some(3.0));
    assert_eq!(
        out.reason,
        ChangeQualification::Numerical(ChangeReason::Ready)
    );
    for availability in [A::Warming, A::Partial, A::Stale, A::Unavailable] {
        let mut bad = raw;
        bad.availability = availability;
        let blocked = qualify(series, &bad, Some(2));
        assert_eq!(blocked.series.value, None);
        assert_eq!(blocked.reason, ChangeQualification::SourceUnavailable);
    }
}
#[test]
fn qualified_read_model_refuses_foreign_identity_time_and_retained_fact() {
    let s = settings();
    let o = ready(&s);
    let raw = o.snapshot(2 * P + 1).unwrap();
    let series = numerical(&s);
    let mut cases = [series; 4];
    cases[0].settings_fingerprint ^= 1;
    cases[1].assessed_at_us += 1;
    cases[2].source_generation += 1;
    cases[3]
        .current
        .as_mut()
        .unwrap()
        .fact
        .details
        .long_account_fraction = 0.5;
    for forged in cases {
        let out = qualify(forged, &raw, Some(2));
        assert_eq!(out.series.value, None);
        assert_eq!(out.reason, ChangeQualification::IncompatibleIdentity);
    }
}
#[test]
fn reason_codes_are_closed_and_metric_projection_preserves_qualified_bits() {
    for code in 1..=10 {
        let reason = ChangeQualification::from_code(code).unwrap();
        assert_eq!(reason.code(), code);
        assert!(!reason.label().is_empty());
    }
    for code in [0, 11, u8::MAX] {
        assert!(ChangeQualification::from_code(code).is_err());
    }
    let s = settings();
    let o = ready(&s);
    let out = qualify(numerical(&s), &o.snapshot(2 * P + 1).unwrap(), Some(2));
    let metric = out.as_metric();
    assert_eq!(metric.value.map(f64::to_bits), Some(3.0f64.to_bits()));
    assert_eq!(metric.identity, out.series.identity);
    assert_eq!(metric.observed_at_us, out.series.assessed_at_us);
    assert_eq!(metric.limitations, out.limitations);
    assert_eq!(metric.availability, out.availability);
}
#[test]
fn incompatible_formula_unit_window_and_ready_value_are_never_qualified() {
    let s = settings();
    let raw = ready(&s).snapshot(2 * P + 1).unwrap();
    let series = numerical(&s);
    let mut cases = [series; 6];
    cases[0].identity.metric = crate::MetricId::OpenInterestChange;
    cases[1].identity.formula = crate::FormulaId::OpenInterestChangeV1;
    cases[2].identity.unit = v2_runtime_core::MeasurementUnit::Fraction;
    cases[3].identity.window_us += 1;
    cases[4].value = Some(f64::NAN);
    cases[5].value = None;
    for series in cases {
        let out = qualify(series, &raw, Some(2));
        assert_eq!(out.series.value, None);
        assert_eq!(out.reason, ChangeQualification::IncompatibleIdentity);
    }
}

#[test]
fn unrepresentable_application_order_cannot_qualify_a_cached_ready_value() {
    let s = settings();
    let raw = ready(&s).snapshot(2 * P + 1).unwrap();
    let series = numerical(&s);
    let exhausted = qualify(series, &raw, None);
    assert_eq!(exhausted.series.value, None);
    assert_eq!(exhausted.application_ordinal, None);
    assert!(exhausted.limitations.contains(L::ArithmeticOverflow));
    let invalid = qualify(series, &raw, Some(0));
    assert_eq!(invalid.series.value, None);
    assert_eq!(invalid.reason, ChangeQualification::IncompatibleIdentity);
}

#[test]
fn repeated_qualification_retains_same_source_unavailable_reason_without_a_number() {
    let s = settings();
    let mut raw = ready(&s).snapshot(2 * P + 1).unwrap();
    for availability in [A::Warming, A::Partial, A::Stale, A::Unavailable] {
        raw.availability = availability;
        let once = qualify(numerical(&s), &raw, Some(2));
        let twice = qualify(once.series, &raw, once.application_ordinal);
        assert_eq!(twice, once);
        assert_eq!(twice.reason, ChangeQualification::SourceUnavailable);
        assert!(twice.series.value.is_none());
    }
}
#[test]
fn repeated_qualification_never_restores_missing_value_or_accepts_invalid_present_value() {
    let s = settings();
    let raw = ready(&s).snapshot(2 * P + 1).unwrap();
    let mut unavailable = raw;
    unavailable.availability = A::Unavailable;
    let blocked = qualify(numerical(&s), &unavailable, Some(2));
    let restored = qualify(blocked.series, &raw, blocked.application_ordinal);
    assert!(restored.series.value.is_none());
    assert_eq!(restored.reason, ChangeQualification::IncompatibleIdentity);
    for value in [f64::NAN, f64::INFINITY, -2.0] {
        let mut invalid = numerical(&s);
        invalid.value = Some(value);
        let out = qualify(invalid, &unavailable, Some(2));
        assert_eq!(out.reason, ChangeQualification::IncompatibleIdentity);
        assert!(out.series.value.is_none());
    }
}

#[test]
fn publication_gate_preserves_raw_evidence_and_existing_precedence() {
    use crate::positioning::snapshot::GlobalAccountPublicationGate;
    let s = settings();
    let raw = ready(&s).snapshot(2 * P + 1).unwrap();
    for (generation, authoritative, expected) in [
        (raw.source_generation, true, A::Authoritative),
        (raw.source_generation + 1, true, A::Warming),
        (raw.source_generation, false, A::Unavailable),
        (raw.source_generation + 1, false, A::Unavailable),
    ] {
        let mut actual = raw;
        apply_publication_gate(
            &mut actual,
            GlobalAccountPublicationGate {
                ingress_generation: generation,
                ingress_authoritative: authoritative,
            },
        );
        assert_eq!(actual.availability, expected);
        assert_eq!(
            actual.limitations.contains(L::SourceUnavailable),
            generation > raw.source_generation
        );
        assert_eq!(
            actual.limitations.contains(L::AdmissionLoss),
            !authoritative
        );
        actual.availability = raw.availability;
        actual.limitations = raw.limitations;
        assert_eq!(
            actual, raw,
            "gate may only change availability and limitations"
        );
    }
}

#[test]
fn publication_gate_layout_accounts_for_optional_metadata_and_snapshot_padding() {
    use crate::positioning::snapshot::GlobalAccountPublicationGate as G;
    // All current fields except this gate, measured by the same compiler/target.
    // Optional box pointers are inline metadata; their payload heaps are separate.
    #[allow(dead_code)]
    struct Before {
        publication_qualification: Option<Box<crate::PublicationQualificationSnapshot>>,
        public_trades: Option<Box<crate::PublicTradeSnapshot>>,
        market_transport: Option<Box<crate::MarketTransportSnapshot>>,
        point_currency: Option<Box<crate::PointCurrencyQualitySnapshot>>,
        top_position: Option<Box<crate::snapshot::TopTraderPositionPublication>>,
        top_account: Option<Box<crate::snapshot::TopTraderAccountPublication>>,
        schema_version: u32,
        settings_revision: u64,
        settings_fingerprint: u64,
        published_at_us: u64,
        families: Box<[crate::FamilySnapshot]>,
        metrics: Box<[crate::MetricSnapshot]>,
        reference: Option<crate::ReferenceObservationSnapshot>,
        open_interest: Option<crate::OpenInterestObservationSnapshot>,
        liquidation: Option<crate::liquidation::LiquidationObservationSnapshot>,
        global_account: Option<crate::positioning::snapshot::GlobalAccountObservationSnapshot>,
        global_account_change: Option<QualifiedGlobalAccountChangeSnapshot>,
    }
    println!(
        "gate_bytes={} optional_gate_bytes={} snapshot_bytes={}",
        size_of::<G>(),
        size_of::<Option<G>>(),
        size_of::<crate::ObservationSnapshot>()
    );
    assert_eq!(size_of::<G>(), 16);
    assert_eq!(size_of::<Option<G>>(), 16);
    println!(
        "before_snapshot_bytes={} added_snapshot_bytes={}",
        size_of::<Before>(),
        size_of::<crate::ObservationSnapshot>() - size_of::<Before>()
    );
    assert_eq!(
        size_of::<crate::ObservationSnapshot>(),
        size_of::<Before>() + 16
    );
}
