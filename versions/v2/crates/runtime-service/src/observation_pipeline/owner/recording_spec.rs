use super::*;
use crate::observation_pipeline::{
    ingress::ObservationIngress,
    linked_recorder_supervisor::LinkedRecorderState,
    mapper,
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_owner::OpenInterestOwner,
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    point_transport,
    status::point_currency_spec::fixture::{bound_item, quality_status, source},
};
use std::sync::{Arc, RwLock};
use v2_market_dataset::{
    BaseCaptureRunId, ObservationRecorderSet, RecordedQualityApplication, read_observation_family,
};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

#[test]
fn ordinary_capture_keeps_rpi_ordinals_across_recording_off_and_capture_rotation() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.companion_recording_enabled = true;
    let settings = SettingsPort::new().apply(c).unwrap();
    let root = std::env::temp_dir().join(format!("v2-owner-rpi-context-{}", std::process::id()));
    let authority = CaptureBindingAuthority::default();
    let mut rpi = RpiTradeState::new(&settings);
    let mut expected = Vec::new();
    for sequence in 1..=3 {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::FuturesPublicTrade,
            IdentityProvenance::PayloadVerified,
            7,
            settings.revision(),
            settings.fingerprint(),
        );
        let payload = ObservationPayload::ExecutedTradeRpi {
            side: TradeSide::Buy,
            buyer_is_maker: false,
            price: 100.0,
            total_quantity: 4.0,
            non_rpi_quantity: Some(3.0),
        };
        let mut item = mapper::direct_work_item(
            Observation::new(
                ObservationHeader::new(
                    payload.data_class(),
                    payload.family(),
                    ProviderSampleIdentity::new(source, sequence, sequence * 10, sequence * 10 + 1)
                        .unwrap(),
                    [],
                ),
                payload,
            ),
            &settings,
        )
        .unwrap();
        let id = BaseCaptureRunId::new(format!("rpi-{sequence}")).unwrap();
        let recorder = (sequence > 1).then(|| {
            Arc::new(
                ObservationRecorderSet::start(root.clone(), settings.clone(), id.clone(), 4, 4)
                    .unwrap(),
            )
        });
        if let Some(recorder) = &recorder {
            authority.publish(Some(recorder.clone()));
            item.capture_binding = authority.bind_exact(id.as_str());
        }
        let outcome = rpi.apply(&item);
        let work = OpenInterestWorkResult {
            continue_pipeline: true,
            metrics: Box::new([]),
            context: None,
            quality_application: None,
        };
        persist(&item, &rpi, outcome, None, work);
        expected.push(rpi.metrics().to_vec());
        drop(item);
        authority.publish(None);
        if let Some(recorder) = recorder {
            Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
            let data = read_observation_family(
                &root,
                &id,
                settings.revision(),
                settings.fingerprint(),
                ObservationFamily::ExecutedTrade,
            )
            .unwrap();
            assert_eq!(data.records.len(), 1);
            assert_eq!(
                data.records[0]
                    .input_context
                    .as_ref()
                    .unwrap()
                    .rpi
                    .unwrap()
                    .application_ordinal,
                Some(sequence)
            );
            assert_eq!(data.records[0].metrics.as_ref(), expected.last().unwrap());
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn actual_owner_quality_refusal_is_recorded_and_replay_does_not_apply_it() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.current_open_interest_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let root = std::env::temp_dir().join(format!("v2-owner-input-context-{}", std::process::id()));
    let id = BaseCaptureRunId::new("owner-input-context").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), id.clone(), 8, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let (ingress, _receiver) = ObservationIngress::bounded(settings.clone());
    let (audit, _audit_receiver) = OpenInterestAuditIngress::bounded(8, authority.clone());
    let mut owner = OpenInterestOwner::new(
        &settings,
        Arc::new(RwLock::new(None)),
        Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
        audit,
    );
    let rpi = RpiTradeState::new(&settings);
    let now = crate::now_us();
    let origin = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::CurrentOpenInterest,
        IdentityProvenance::PayloadVerified,
        7,
        settings.revision(),
        settings.fingerprint(),
    );
    let payload = ObservationPayload::CurrentOpenInterest {
        open_interest_base: 10.0,
        requested_cadence_us: settings.candidate().open_interest_poll_us,
        observed_cadence_us: None,
        rate_limited: false,
    };
    let mut seed = bound_item(
        &ingress,
        &settings,
        Observation::new(
            ObservationHeader::new(
                payload.data_class(),
                payload.family(),
                ProviderSampleIdentity::new(origin, 1, now, now).unwrap(),
                [],
            ),
            payload,
        ),
    );
    seed.capture_binding = authority.bind_exact(id.as_str());
    let work = owner.apply(&seed, now, None, LinkedRecorderState::RecordingDisabled);
    assert!(work.continue_pipeline);
    persist(&seed, &rpi, None, None, work);
    drop(seed);
    let binding = source(&settings, 7);
    let mut quality = point_transport::oi_quality_item(
        &ingress,
        &quality_status(1, 0, false),
        &binding,
        &settings,
        2,
        now + 1,
    )
    .unwrap();
    quality.capture_binding = authority.bind_exact(id.as_str());
    let work = owner.apply(
        &quality,
        now + 1,
        None,
        LinkedRecorderState::RecordingDisabled,
    );
    persist(&quality, &rpi, None, None, work);
    // A valid newer quality payload carries a copied old seal and repeated
    // ordinal. Refusal must not be replayed as an applied source failure.
    let mut refused = point_transport::oi_quality_item(
        &ingress,
        &quality_status(1, 1, true),
        &binding,
        &settings,
        2,
        now + 2,
    )
    .unwrap();
    refused.point = quality.point.clone();
    refused.capture_binding = quality.capture_binding.clone();
    assert!(
        matches!(refused.observation.payload, ObservationPayload::OpenInterestSourceQuality(q) if q.is_semantically_valid())
    );
    drop(quality);
    let quality = refused;
    let work = owner.apply(
        &quality,
        now + 2,
        None,
        LinkedRecorderState::RecordingDisabled,
    );
    persist(&quality, &rpi, None, None, work);
    drop(quality);
    authority.publish(None);
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    let rows = read_observation_family(
        &root,
        &id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::CurrentOpenInterest,
    )
    .unwrap();
    assert_eq!(rows.records.len(), 3);
    let quality = rows
        .records
        .iter()
        .filter(|r| {
            matches!(
                r.observation.payload,
                ObservationPayload::OpenInterestSourceQuality(_)
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        quality[0]
            .input_context
            .as_ref()
            .unwrap()
            .quality_application,
        Some(RecordedQualityApplication::Applied)
    );
    assert_eq!(
        quality[1]
            .input_context
            .as_ref()
            .unwrap()
            .quality_application,
        Some(RecordedQualityApplication::Refused)
    );
    assert_eq!(
        quality[1].input_context.as_ref().unwrap().point,
        None,
        "altered seal cannot export native provenance"
    );
    let end = rows
        .records
        .iter()
        .map(|r| r.input_context.as_ref().unwrap().recorded_at_us)
        .max()
        .unwrap();
    let replay = v2_market_dataset::replay_open_interest_records_at(&rows.records, end)
        .unwrap()
        .unwrap();
    owner.refresh(end);
    let actual = owner
        .snapshot(None, LinkedRecorderState::RecordingDisabled)
        .unwrap();
    assert_eq!(replay.current_quality, actual.current_quality);
    assert_eq!(replay.current, actual.current);
    std::fs::remove_dir_all(root).unwrap();
}
