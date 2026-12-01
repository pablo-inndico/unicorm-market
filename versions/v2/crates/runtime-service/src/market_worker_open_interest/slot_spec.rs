use super::*;
use std::{cell::Cell, sync::Arc};
use v2_runtime_core::{
    OpenInterestSample, SettingsCandidate, SettingsPort, SourceIdentity, SourceVenue,
};

fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}

fn event(settings: &SharedSettingsSnapshot) -> MarketEvent {
    MarketEvent::OpenInterest(OpenInterestSample {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: settings.pair().as_str().to_owned(),
            sequence: 1,
            event_time_us: 10,
            receive_time_us: 11,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
        },
        open_interest_base: 2.0,
        requested_cadence_us: settings.candidate().open_interest_poll_us,
        observed_cadence_us: None,
        rate_limited: false,
    })
}

#[test]
fn epoch_is_allocated_only_after_actual_successful_start() {
    let settings = settings();
    let epoch = Cell::new(0);
    let failed = start_source::<()>(
        settings.clone(),
        || Err("injected start failure".into()),
        || {
            epoch.set(epoch.get() + 1);
            Some(epoch.get())
        },
    );
    assert!(failed.is_err());
    assert_eq!(epoch.get(), 0);
    let started = start_source(
        settings,
        || Ok(()),
        || {
            epoch.set(epoch.get() + 1);
            Some(epoch.get())
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(started.binding().generation(), 1);
}

#[test]
fn captured_event_keeps_its_source_epoch_after_a_later_allocation() {
    let settings = settings();
    let epoch = Cell::new(7);
    let source = start_source(settings.clone(), || Ok(()), || Some(epoch.get()))
        .unwrap()
        .unwrap();
    let captured = source.capture(event(&settings)).unwrap();
    epoch.set(8);
    let (_, binding) = captured.into_parts();
    assert_eq!(binding.generation(), 7);
    assert_eq!(source.binding().generation(), 7);
    assert!(Arc::ptr_eq(binding.created_with(), &settings));
}

#[test]
fn an_exhausted_epoch_drops_the_started_source_without_installing_it() {
    struct Dropped<'a>(&'a Cell<bool>);
    impl Drop for Dropped<'_> {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let dropped = Cell::new(false);
    let source = start_source(settings(), || Ok(Dropped(&dropped)), || None).unwrap();
    assert!(source.is_none());
    assert!(dropped.get());
}

#[test]
fn transport_binding_reads_complete_snapshots_and_rejects_changed_cadence_or_pair() {
    let settings = settings();
    let source = start_source(settings.clone(), || Ok(()), || Some(1))
        .unwrap()
        .unwrap();
    let mut candidate = settings.candidate().clone();
    candidate.leverage = 2.0;
    let leverage = SettingsPort::new().apply(candidate.clone()).unwrap();
    assert!(source.binding().matches_settings(&leverage));
    candidate.open_interest_poll_us += 1_000_000;
    let cadence = SettingsPort::new().apply(candidate).unwrap();
    assert!(!source.binding().matches_settings(&cadence));
    let other = SettingsPort::new()
        .apply(SettingsCandidate::minimal("ETHUSDT"))
        .unwrap();
    assert!(!source.binding().matches_settings(&other));
}
