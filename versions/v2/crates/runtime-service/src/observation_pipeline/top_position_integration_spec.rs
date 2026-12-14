//! Actual bounded F3 source/owner/publication/optional-recording integration.
use super::*;
use v2_market_dataset::{
    TopTraderPositionPublicationContext, TopTraderPositionReplayTarget,
    replay_top_position_publication_at,
};
use v2_market_observation::{ObservationAvailability as A, ObservationFamily as F};
mod fixture;
mod helpers;
mod ownership;
#[test]
#[ignore = "owned native F3 fixture; explicit source/artifact/resource admission required"]
fn native_f3_recording_off_publishes_two_periods_without_market_history() {
    let proof = fixture::exercise(false, fixture::Mode::Data);
    assert!(proof.capture.is_none());
    assert_eq!(
        proof
            .snapshot
            .top_position
            .as_ref()
            .unwrap()
            .change
            .series
            .value,
        Some(3.0)
    );
    assert!(TopTraderPositionPublicationContext::from_snapshot(&proof.snapshot).is_some());
}
#[test]
#[ignore = "owned native F3 fixture; explicit source/artifact/resource admission required"]
fn native_f3_recording_on_preserves_exact_inputs_and_replays_actual_publication() {
    let proof = fixture::exercise(true, fixture::Mode::Data);
    let capture = proof.capture.unwrap();
    assert!(capture.incomplete.is_none() && capture.losses.is_empty());
    let p = proof.snapshot.top_position.as_ref().unwrap();
    let context = TopTraderPositionPublicationContext::from_snapshot(&proof.snapshot).unwrap();
    let target = TopTraderPositionReplayTarget {
        assessed_at_us: p.raw.assessed_at_us,
        source_generation: p.raw.source_generation,
        application_ordinal: p.change.application_ordinal,
    };
    let replay =
        replay_top_position_publication_at(&capture, proof.settings, target, Some(&context))
            .unwrap();
    assert_eq!(replay.publication, p.as_ref().clone());
    let mut ordinals = std::collections::BTreeSet::new();
    let mut facts = 0;
    for row in capture.records {
        let c = row.top_position_change.as_ref().expect("missing actual P1");
        assert!(
            ordinals.insert((
                row.observation.header.sample.source.source_generation,
                c.application_ordinal
            )),
            "duplicate recording"
        );
        assert_eq!(row.metrics.len(), 1);
        assert_eq!(row.metrics[0].observed_at_us, c.admitted_at_us);
        if let v2_market_observation::ObservationPayload::TopTraderPositionRatioDetails(d) =
            row.observation.payload
        {
            assert!([1.0, 4.0].contains(&d.long_short_ratio));
            assert_eq!(d.long_position_fraction.to_bits(), 0.6f64.to_bits());
            facts += 1;
        }
    }
    assert_eq!(facts, 2);
}
#[test]
#[ignore = "owned native F3 fixture; explicit source/artifact/resource admission required"]
fn native_f3_missing_and_rejected_access_stay_local_with_private_settings_and_capture() {
    let missing = fixture::exercise(false, fixture::Mode::Missing);
    let p = missing.snapshot.top_position.as_ref().unwrap();
    assert_eq!(p.raw.availability, A::Unavailable);
    assert_eq!(p.raw.quality.unwrap().details.kind,v2_market_observation::positioning::top_position::quality::TopTraderPositionQualityKind::MissingCredential);
    let rejected = fixture::exercise(false, fixture::Mode::RejectedRotation);
    let p = rejected.snapshot.top_position.as_ref().unwrap();
    assert!(p.access_blocked);
    assert_eq!(p.raw.availability, A::Unavailable);
    assert!(p.change.series.value.is_none());
    assert!(
        p.access_origin
            .unwrap()
            .header
            .sample
            .source
            .settings_revision
            < rejected.settings.revision()
    );
}
