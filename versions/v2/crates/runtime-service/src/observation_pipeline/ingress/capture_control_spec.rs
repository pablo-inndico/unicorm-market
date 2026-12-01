//! Controlled source/real companion writer: no Binance transport is involved.
use super::super::*;
use crate::{
    evidence_pipeline_worker::capture_fixture::CaptureFixture,
    observation_pipeline::{
        mapper::map_accepted_event, open_interest_audit::CaptureBindingAuthority,
    },
};
use std::path::PathBuf;
use v2_market_dataset::{BaseCaptureRunId, ObservationRecorderSet};
use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, MarketEvent, SettingsCandidate, SettingsPort,
    SourceIdentity, SourceVenue,
};

struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn trade(settings: &SharedSettingsSnapshot, sequence: u64) -> ObservationWorkItem {
    let event = MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".into(),
            sequence,
            event_time_us: 1000,
            receive_time_us: 1005,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
        },
        side: AggressorSide::Buy,
        price: 100.25,
        quantity: 2.5,
    });
    map_accepted_event(&event, settings).unwrap()
}
#[test]
fn diagnostic_publication_never_loses_the_selected_capture_epoch() {
    let root =
        Root(std::env::temp_dir().join(format!("v2-control-ingress-{}", std::process::id())));
    std::fs::create_dir(&root.0).unwrap();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let id = BaseCaptureRunId::new("control-ingress-a").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.0.clone(), settings.clone(), id.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    assert!(authority.publish(Some(recorder.clone())));
    let mut metadata = crate::evidence_recorder::empty_recorder_status();
    metadata.source_revision = settings.revision();
    metadata.source_fingerprint = settings.fingerprint();
    metadata.capture_run_id = id.as_str().to_owned();
    let source = CaptureFixture::new(&settings, Arc::new(RwLock::new(metadata)));
    let (ingress, mut receiver) = ObservationIngress::bounded_linked(
        settings.clone(),
        Some(source.link()),
        authority.clone(),
    );
    let cache = source.metadata();
    let held = cache.write().unwrap();
    let accepted = ingress.try_publish(trade(&settings, 1));
    drop(held);
    let selected = receiver.try_next().unwrap();
    let bound_during_statistics_write = selected.capture_binding.id() == Some(&id);
    let full_settings = Arc::ptr_eq(&selected.settings, &settings);
    source.set_capture(&settings, "control-ingress-b");
    let transition_accepted = ingress.try_publish(trade(&settings, 2));
    let transition = receiver.try_next().unwrap();
    let no_fallback = transition.capture_binding.id().is_none();
    let original_kept = selected.capture_binding.id() == Some(&id);
    drop((selected, transition, ingress, receiver));
    assert!(authority.publish(None));
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    assert_eq!(accepted, IngressOutcome::Accepted);
    assert_eq!(transition_accepted, IngressOutcome::Accepted);
    assert!(full_settings && no_fallback);
    assert!(
        bound_during_statistics_write && original_kept,
        "diagnostic publication refused an eligible fact or moved its selected epoch"
    );
}
