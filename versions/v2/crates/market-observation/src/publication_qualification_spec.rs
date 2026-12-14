use super::*;
use crate::*;
fn metric() -> MetricSnapshot {
    let mut r = RpiExecutedReducer::new(1000, 4).unwrap();
    r.apply(RpiExecutedTrade {
        sequence: 1,
        receive_time_us: 10,
        total_quantity: 4.0,
        non_rpi_quantity: Some(3.0),
    });
    r.snapshot().quantity
}
#[test]
fn copied_trade_loss_suppresses_value_and_preserves_prior_stale_reason() {
    let mut m = metric();
    m.availability = ObservationAvailability::Stale;
    m.limitations.insert(LimitationCode::StaleInput);
    TradePublicationQualification {
        current: true,
        lost: true,
    }
    .apply(&mut m);
    assert_eq!(m.value, None);
    assert_eq!(m.availability, ObservationAvailability::Stale);
    assert!(m.limitations.contains(LimitationCode::AdmissionLoss));
    assert!(m.limitations.contains(LimitationCode::StaleInput));
}
#[test]
fn copied_source_health_refusal_is_not_relabelled_as_admission_loss() {
    let mut m = metric();
    OpenInterestPublicationQualification {
        relative_current: false,
        marked_current: true,
        quality_blocked: true,
    }
    .apply(&mut m, false);
    assert_eq!(m.value, None);
    assert!(m.limitations.contains(LimitationCode::SourceUnavailable));
    assert!(!m.limitations.contains(LimitationCode::AdmissionLoss));
}
#[test]
fn healthy_gate_preserves_all_numeric_bits_and_qualification_is_bounded() {
    let mut m = metric();
    let original = m;
    TradePublicationQualification {
        current: true,
        lost: false,
    }
    .apply(&mut m);
    assert_eq!(m, original);
    assert!(std::mem::size_of::<PublicationQualificationSnapshot>() <= 256);
}
