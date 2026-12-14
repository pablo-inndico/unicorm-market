//! Pure F1 publication contract; no lifecycle worker, socket or filesystem.
use super::*;
use crate::observation_pipeline::{family_state::initial_families, mapper};
use v2_market_observation::{
    positioning::{GLOBAL_ACCOUNT_PERIOD_US as P, GlobalAccountRatioDetails},
    *,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn settings(enabled: bool) -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = enabled;
    c.observation_policy.sampled_queue_capacity = 1;
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    SettingsPort::new().apply(c).unwrap()
}
fn input(s: &SharedSettingsSnapshot, n: u64, end: u64, ratio: f64) -> ObservationWorkItem {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::GlobalAccountRatio,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::GlobalAccountRatio,
            ProviderSampleIdentity::new(source, 0, end, end + 10).unwrap(),
            [],
        ),
        ObservationPayload::GlobalAccountRatioDetails(GlobalAccountRatioDetails {
            long_short_ratio: ratio,
            long_account_fraction: 0.4,
            short_account_fraction: 0.6,
            period_us: P,
            period_end_us: end,
            request_started_us: end + 1,
            request_sequence: n,
        }),
    );
    mapper::direct_work_item(observation, s).unwrap()
}
#[test]
fn paired_owner_assessment_reuses_exact_source_identity_clock_and_cached_change() {
    let s = settings(true);
    let mut owner = PositioningOwner::new(&s);
    let mut families = initial_families(&s);
    assert!(
        owner
            .apply(&input(&s, 1, P, 1.0), P + 20, &mut families)
            .is_some()
    );
    assert!(
        owner
            .apply(&input(&s, 2, 2 * P, 4.0), 2 * P + 20, &mut families)
            .is_some()
    );
    let (raw, change) = owner.snapshot_pair(2 * P + 30).unwrap();
    assert_eq!(raw, owner.snapshot(2 * P + 30).unwrap());
    assert_eq!(raw.assessed_at_us, change.series.assessed_at_us);
    assert_eq!(change.series.current.unwrap().fact, raw.latest.unwrap());
    assert_eq!(change.series.value, Some(3.0));
    assert_eq!(change.application_ordinal, Some(2));
    assert_eq!(change.series.settings_fingerprint, s.fingerprint());
    assert!(std::sync::Arc::ptr_eq(owner.state.settings_snapshot(), &s));
}
#[test]
fn paired_owner_disabled_is_absent_and_staleness_never_changes_provider_fact() {
    let s = settings(false);
    assert!(PositioningOwner::new(&s).snapshot_pair(P).is_none());
    let s = settings(true);
    let mut owner = PositioningOwner::new(&s);
    let mut families = initial_families(&s);
    owner
        .apply(&input(&s, 1, P, 1.0), P + 20, &mut families)
        .unwrap();
    owner
        .apply(&input(&s, 2, 2 * P, 4.0), 2 * P + 20, &mut families)
        .unwrap();
    let old_fact = owner.snapshot(2 * P + 30).unwrap().latest;
    let (raw, change) = owner.snapshot_pair(5 * P).unwrap();
    assert_eq!(raw.latest, old_fact);
    assert!(change.series.value.is_none());
    assert_eq!(change.availability, ObservationAvailability::Stale);
}

fn publication_case(
    pending_generation: bool,
    recorder_failed: bool,
    saturated: bool,
    preserving_full: bool,
) -> ObservationSnapshot {
    use crate::observation_pipeline::{
        ingress::{IngressOutcome, ObservationIngress},
        linked_recorder_supervisor::LinkedRecorderState as R,
        status::{ObservationCache, ObservationSnapshotState, publish_snapshot},
    };
    let s = settings(true);
    let now = crate::now_us();
    let mut owner = PositioningOwner::new(&s);
    let mut families = initial_families(&s);
    owner
        .apply(&input(&s, 1, now - P - 50, 1.0), now - 20, &mut families)
        .unwrap();
    owner
        .apply(&input(&s, 2, now - 50, 4.0), now - 10, &mut families)
        .unwrap();
    let (raw, change) = owner.snapshot_pair(now).unwrap();
    let (ingress, _receiver) = ObservationIngress::bounded(s.clone());
    if pending_generation || saturated {
        let mut item = input(&s, 3, now - 40, 5.0);
        item.observation.header.sample.source.source_generation = 2;
        assert_eq!(ingress.try_publish(item), IngressOutcome::Accepted);
    }
    if saturated {
        // The existing lossy API records a loss; preserving F1 Full is tested separately.
        for n in 4..=s.candidate().observation_policy.sampled_queue_capacity as u64 + 4 {
            let mut item = input(&s, n, now - 40, 5.0);
            item.observation.header.sample.source.source_generation = 2;
            if ingress.try_publish(item) == IngressOutcome::Full {
                break;
            }
        }
        assert!(
            ingress
                .snapshot()
                .family(ObservationFamily::GlobalAccountRatio)
                .unwrap()
                .drops
                > 0
        );
    }
    if preserving_full {
        let queued = input(&s, 3, now - 40, 5.0);
        assert!(ingress.try_publish_positioning(queued).is_ok());
        let mut refused = input(&s, 4, now - 40, 5.0);
        refused.observation.header.sample.source.source_generation = 2;
        let (outcome, _) = ingress.try_publish_positioning(refused).unwrap_err();
        assert_eq!(outcome, IngressOutcome::Full);
        let summary = ingress.snapshot();
        let summary = summary
            .family(ObservationFamily::GlobalAccountRatio)
            .unwrap();
        assert_eq!(summary.generation, 1);
        assert_eq!(summary.drops, 0);
        assert!(summary.authoritative);
    }
    let cache = ObservationCache::new();
    assert!(publish_snapshot(
        &cache,
        &ingress,
        None,
        if recorder_failed {
            R::RecorderStartFailed
        } else {
            R::RecordingDisabled
        },
        &s,
        ObservationSnapshotState {
            public_trades: None,
            reference_point_witness: None,
            oi_point_witness: None,
            reference_witness: None,
            rpi_fact: None,
            top_account: None,
            top_position: None,
            families: &families,
            metrics: &[],
            reference: None,
            open_interest: None,
            liquidation: None,
            global_account: Some(raw),
            global_account_change: Some(change)
        }
    ));
    (*cache.try_snapshot().unwrap()).clone()
}
#[test]
fn published_change_reuses_source_assessment_and_ignores_recording_failure() {
    for recorder_failed in [false, true] {
        let snapshot = publication_case(false, recorder_failed, false, false);
        let raw = snapshot.global_account.unwrap();
        let change = snapshot.global_account_change.unwrap();
        assert_eq!(change.series.value, Some(3.0));
        assert_eq!(change.availability, ObservationAvailability::Authoritative);
        assert_eq!(change.series.current.unwrap().fact, raw.latest.unwrap());
        assert_eq!(change.series.assessed_at_us, raw.assessed_at_us);
        if recorder_failed {
            let family =
                &snapshot.families[usize::from(ObservationFamily::GlobalAccountRatio.code() - 1)];
            assert!(family.limitations.contains(&LimitationCode::RecorderLoss));
        }
    }
}
#[test]
fn published_change_loses_numeric_authority_while_a_new_generation_is_pending() {
    let snapshot = publication_case(true, false, false, false);
    let raw = snapshot.global_account.unwrap();
    let change = snapshot.global_account_change.unwrap();
    assert_eq!(raw.availability, ObservationAvailability::Warming);
    assert_eq!(change.availability, raw.availability);
    assert!(change.series.value.is_none());
    assert_eq!(change.series.current.unwrap().fact, raw.latest.unwrap());
}
#[test]
fn published_change_is_unavailable_after_lossy_ingress_admission_loss() {
    let snapshot = publication_case(false, false, true, false);
    let change = snapshot.global_account_change.unwrap();
    assert_eq!(change.availability, ObservationAvailability::Unavailable);
    assert!(change.series.value.is_none());
    assert!(change.limitations.contains(LimitationCode::AdmissionLoss));
}

#[test]
fn published_change_survives_preserving_full_without_committing_refused_generation() {
    let snapshot = publication_case(false, false, false, true);
    let change = snapshot.global_account_change.unwrap();
    assert_eq!(change.series.value, Some(3.0));
    assert_eq!(change.availability, ObservationAvailability::Authoritative);
}

#[test]
fn publication_retains_the_exact_ingress_gate_independent_of_recorder_health() {
    use v2_market_observation::positioning::snapshot::GlobalAccountPublicationGate as G;
    for (pending, recorder, lossy, preserving, generation, authoritative) in [
        (false, false, false, false, 0, true),
        (false, true, false, false, 0, true),
        (true, false, false, false, 2, true),
        (false, false, true, false, 2, false),
        (false, false, false, true, 1, true),
    ] {
        let snapshot = publication_case(pending, recorder, lossy, preserving);
        assert_eq!(
            snapshot.global_account_publication_gate,
            Some(G {
                ingress_generation: generation,
                ingress_authoritative: authoritative,
            })
        );
    }
    assert!(
        ObservationSnapshot::empty(1, 2, P)
            .global_account_publication_gate
            .is_none()
    );
}

#[path = "positioning_owner_change_spec/wire_spec.rs"]
mod wire_spec;
