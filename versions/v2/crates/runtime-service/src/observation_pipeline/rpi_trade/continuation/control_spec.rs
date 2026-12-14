//! Borrowed original-cursor controls, not native export or memory acceptance.
use super::{super::*, *};
use std::sync::Arc;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

pub(in crate::observation_pipeline) fn item(
    settings: &SharedSettingsSnapshot,
    generation: u64,
    sequence: u64,
) -> ObservationWorkItem {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        generation,
        settings.revision(),
        settings.fingerprint(),
    );
    ObservationWorkItem {
        point: Default::default(),
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                ProviderSampleIdentity::new(source, sequence, sequence * 10, sequence * 10 + 1)
                    .unwrap(),
                [],
            ),
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 100.0,
                total_quantity: 4.0,
                non_rpi_quantity: Some(3.0),
            },
        ),
        settings: settings.clone(),
        admitted_at_us: 0,
        capture_binding: CaptureBinding::unbound(),
    }
}
fn settings() -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 1;
    SettingsPort::new().apply(candidate).unwrap()
}
#[test]
fn idle_and_exhausted_shells_keep_original_cancel_reset_and_owner_life() {
    for empty in [true, false] {
        for terminal in [false, true] {
            for action in 0..3 {
                let settings = settings();
                let mut owner = Some(RpiTradeState::new(&settings));
                if !empty {
                    assert_eq!(
                        owner.as_mut().unwrap().apply(&item(&settings, 0, 1)),
                        Some(RpiReducerOutcome::Applied)
                    );
                }
                let mut capture =
                    RpiShellCapture::try_from((owner.as_ref().unwrap(), &settings, 100)).unwrap();
                if terminal {
                    for row in capture.by_ref() {
                        row.unwrap();
                    }
                    assert_eq!(capture.next(), None);
                }
                let expected = match action {
                    0 => {
                        capture.cancel();
                        RpiContinuationError::Cancelled
                    }
                    1 => {
                        owner.as_mut().unwrap().reducer.as_mut().unwrap().reset();
                        RpiContinuationError::Reset
                    }
                    _ => {
                        drop(owner.take());
                        RpiContinuationError::OwnerGone
                    }
                };
                assert_eq!(
                    capture.validate(),
                    Err(expected),
                    "empty={empty} terminal={terminal} action={action}"
                );
                if terminal {
                    assert_eq!(
                        capture.next(),
                        None,
                        "fused iteration must not hide the separate validity check"
                    );
                }
            }
        }
    }
}

#[test]
fn unread_overwrite_rejects_but_copied_rows_need_no_tag_rescan_or_live_append() {
    let settings = settings();
    let mut owner = RpiTradeState::new(&settings);
    owner.apply(&item(&settings, 0, 1));
    let mut unread = RpiShellCapture::try_from((&owner, &settings, 100)).unwrap();
    let mut copied = RpiShellCapture::try_from((&owner, &settings, 100)).unwrap();
    let original = copied.next().unwrap().unwrap();
    for sequence in 2..=34 {
        assert_eq!(
            owner.apply(&item(&settings, 0, sequence)),
            Some(RpiReducerOutcome::Applied)
        );
    }
    assert_eq!(unread.next(), Some(Err(RpiContinuationError::Overwritten)));
    assert_eq!(unread.next(), None);
    assert_eq!(
        copied.validate(),
        Ok(()),
        "copied slot tags must not be rescanned"
    );
    assert_eq!(
        copied.next(),
        None,
        "later live appends leaked into the original range"
    );
    assert_eq!(original.total_quantity.to_bits(), 4.0f64.to_bits());
}

#[test]
fn delayed_none_and_repeated_validation_do_not_restart_original_expiry() {
    let settings = settings();
    let owner = RpiTradeState::new(&settings);
    let mut capture = RpiShellCapture::try_from((&owner, &settings, 100)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1000));
    assert_eq!(capture.next(), None);
    assert_eq!(capture.validate(), Ok(()));
    std::thread::sleep(std::time::Duration::from_millis(1050));
    assert_eq!(capture.validate(), Err(RpiContinuationError::Expired));
    assert_eq!(capture.next(), None);
}

#[test]
fn disabled_shell_cannot_invent_a_cursor_or_provider_authority() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let owner = RpiTradeState::new(&settings);
    let mut capture = RpiShellCapture::try_from((&owner, &settings, 100)).unwrap();
    assert!(capture.state.domain.is_none());
    assert!(Arc::ptr_eq(&capture.state.settings, &settings));
    capture.cancel();
    assert_eq!(capture.next(), None);
    assert_eq!(capture.validate(), Ok(()));
    assert!(capture.state.latest.is_none());
}
