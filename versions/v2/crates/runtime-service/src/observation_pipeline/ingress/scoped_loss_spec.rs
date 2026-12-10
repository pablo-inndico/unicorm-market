use super::super::*;
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::{mapper::direct_work_item, status::persist_ingress_losses};
use std::sync::atomic::{AtomicU64, Ordering};
use v2_market_dataset::{
    BaseCaptureRunId, ObservationRecorderSet, RecordedInputKind, read_observation_family,
};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
static NEXT: AtomicU64 = AtomicU64::new(0);

fn item(
    settings: &SharedSettingsSnapshot,
    market: MarketFamily,
    rich: bool,
    sequence: u64,
) -> ObservationWorkItem {
    let source = SourceIdentity::new(
        VenueId::Binance,
        market,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        7,
        settings.revision(),
        settings.fingerprint(),
    );
    let payload = if rich {
        ObservationPayload::ExecutedTradeRpi {
            side: TradeSide::Buy,
            buyer_is_maker: false,
            price: 100.0,
            total_quantity: 2.0,
            non_rpi_quantity: Some(1.0),
        }
    } else {
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.0,
            total_quantity: 2.0,
        }
    };
    direct_work_item(
        Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                ProviderSampleIdentity::new(source, sequence, 100, 105).unwrap(),
                [],
            ),
            payload,
        ),
        settings,
    )
    .unwrap()
}

#[test]
fn full_channel_losses_keep_actual_market_role_and_original_capture() {
    exercise(false);
}

#[test]
fn validated_route_only_loss_preserves_source_without_inventing_payload_or_cause() {
    exercise(true);
}

fn exercise(route_only: bool) {
    let root = std::env::temp_dir().join(format!(
        "v2-scoped-loss-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.high_rate_queue_capacity = 1;
    candidate.observation_policy.loss_lineage_capacity = 8;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let id = BaseCaptureRunId::new("scoped-a").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), id.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let mut status = crate::evidence_recorder::empty_recorder_status();
    status.source_revision = settings.revision();
    status.source_fingerprint = settings.fingerprint();
    status.capture_run_id = id.as_str().to_owned();
    let status = CaptureFixture::new(&settings, Arc::new(RwLock::new(status)));
    let (ingress, mut receiver) = ObservationIngress::bounded_linked(
        settings.clone(),
        Some(status.link()),
        authority.clone(),
    );
    let mut expected = Vec::new();
    if route_only {
        let foreign = item(&settings, MarketFamily::CoinM, true, 17);
        assert!(!ingress.record_scoped_trade_loss(
            crate::observation_pipeline::mapper::loss_from_observation(&foreign.observation),
            foreign.observation.header.sample.source,
            &settings
        ));
        let value = item(&settings, MarketFamily::UsdM, true, 17);
        let source = value.observation.header.sample.source;
        assert!(ingress.record_scoped_trade_loss(
            crate::observation_pipeline::mapper::loss_from_observation(&value.observation),
            source,
            &settings
        ));
        expected.push((source, RecordedInputKind::RouteOnly));
    } else {
        assert_eq!(
            ingress.try_publish(item(&settings, MarketFamily::UsdM, false, 1)),
            IngressOutcome::Accepted
        );
        for (index, (market, rich)) in [
            (MarketFamily::UsdM, false),
            (MarketFamily::UsdM, true),
            (MarketFamily::CoinM, false),
            (MarketFamily::CoinM, true),
        ]
        .into_iter()
        .enumerate()
        {
            let value = item(&settings, market, rich, index as u64 + 2);
            expected.push((
                value.observation.header.sample.source,
                if rich {
                    RecordedInputKind::RichTrade
                } else {
                    RecordedInputKind::Ordinary
                },
            ));
            assert_eq!(ingress.try_publish(value), IngressOutcome::Full);
        }
    }
    status.set_capture(&settings, "scoped-b");
    assert!(persist_ingress_losses(&ingress, None));
    drop(receiver.try_next());
    authority.publish(None);
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    let rows = read_observation_family(
        &root,
        &id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert_eq!(rows.losses.len(), expected.len());
    for (loss, (source, kind)) in rows.losses.iter().zip(expected) {
        let scope = loss
            .source_scope
            .expect("loss must retain the actual validated source");
        assert_eq!(scope.source, source);
        assert_eq!(scope.kind, kind);
        assert_eq!(
            loss.cause_code, 0,
            "the old ingress callback did not report a cause"
        );
        assert_eq!((loss.event_time_us, loss.receive_time_us), (100, 105));
    }
    assert_eq!(rows.lineage_overflow, 0);
    std::fs::remove_dir_all(root).unwrap();
}
