use super::fixture::*;
use super::*;
use v2_market_observation::{
    LimitationCode, ObservationPayload,
    positioning::top_position::{
        TOP_TRADER_POSITION_PERIOD_US as P, quality::TopTraderPositionQualityKind as K,
    },
};

#[test]
fn replay_reconstructs_first_access_refusal_after_healthy_and_later_provider_data() {
    for kind in [K::MissingCredential, K::AccessRejected] {
        let (s, mut owner, mut capture) = fixture();
        let mut refusal = quality(&s, 2 * P + 31, 3, K::MissingCredential);
        let ObservationPayload::TopTraderPositionQuality(ref mut q) = refusal.payload else {
            unreachable!()
        };
        q.kind = kind;
        q.request_sequence = (kind == K::AccessRejected).then_some(5);
        refusal.header.limitations = q.limitations();
        append(&mut owner, &s, &mut capture.records, refusal, 2 * P + 31);
        append(
            &mut owner,
            &s,
            &mut capture.records,
            quality(&s, 2 * P + 32, 4, K::Healthy),
            2 * P + 32,
        );
        append(
            &mut owner,
            &s,
            &mut capture.records,
            fact(&s, 6, 3 * P, 3 * P + 1, 8.0),
            3 * P + 2,
        );
        let target = TopTraderPositionReplayTarget {
            assessed_at_us: 3 * P + 2,
            source_generation: 1,
            application_ordinal: Some(9),
        };
        let actual = replay_top_position_pair_at(&capture, s.clone(), target)
            .unwrap()
            .unwrap();
        assert_eq!(actual, owner.snapshot_pair(target.assessed_at_us).unwrap());
        let retained = actual.0.access_refusal.unwrap();
        assert_eq!(retained.header, refusal.header);
        assert_eq!(
            ObservationPayload::TopTraderPositionQuality(retained.details),
            refusal.payload
        );
        assert!(
            actual
                .0
                .limitations
                .contains(LimitationCode::CredentialUnavailable)
        );
        assert!(actual.1.series.value.is_none());
    }
}

#[test]
fn future_or_absent_application_boundary_never_substitutes_for_access_evidence() {
    let (s, _, capture) = fixture();
    let mut t = target(6);
    t.application_ordinal = None;
    assert!(replay_top_position_pair_at(&capture, s.clone(), t).is_err());
    t = target(6);
    t.assessed_at_us -= 1;
    assert!(replay_top_position_pair_at(&capture, s, t).is_err());
}
