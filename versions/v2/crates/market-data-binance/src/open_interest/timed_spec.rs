use super::*;
use crate::source_time::{ParsedOpenInterest, SourceTimeBasis};
fn queue() -> (OpenInterestPoller, mpsc::SyncSender<ParsedOpenInterest>) {
    let (sender, receiver) = mpsc::sync_channel(1);
    (
        OpenInterestPoller {
            receiver,
            stop: Arc::new(AtomicBool::new(false)),
            provenance: SourceProvenanceAuthority::new(3, 5),
            status: Arc::new(Mutex::new(OpenInterestStatus {
                channel_capacity: 1,
                ..Default::default()
            })),
            depth: Arc::new(AtomicU64::new(0)),
            high_water: Arc::new(AtomicU64::new(0)),
            capacity: 1,
        },
        sender,
    )
}
fn parsed(native: bool) -> ParsedOpenInterest {
    let raw = if native {
        r#"{"symbol":"BTCUSDT","openInterest":"12.5","time":1000}"#
    } else {
        r#"{"symbol":"BTCUSDT","openInterest":"12.5"}"#
    };
    parse_sample_with_time(
        raw,
        1_000_000,
        17,
        1_000_000,
        Some(1),
        false,
        &SourceProvenanceAuthority::new(3, 5),
    )
    .unwrap()
}
#[test]
fn same_queue_preserves_sample_evidence_and_accounts_one_dequeue_for_both_apis() {
    let (poller, sender) = queue();
    let original = parsed(true);
    let expected = original.event().clone();
    assert!(!publish_sample(
        &sender,
        original,
        &poller.depth,
        &poller.high_water,
        1
    ));
    assert_eq!(poller.status().channel_depth, 1);
    let (event, proof) = poller.poll_with_time().unwrap().unwrap().into_parts();
    assert_eq!(event, expected);
    assert_eq!(
        proof.basis_for_open_interest(&event),
        Some(SourceTimeBasis::Provider)
    );
    assert_eq!(poller.status().channel_depth, 0);
    assert!(poller.poll_with_time().unwrap().is_none());
    let original = parsed(false);
    let expected = original.event().clone();
    assert!(!publish_sample(
        &sender,
        original,
        &poller.depth,
        &poller.high_water,
        1
    ));
    assert_eq!(poller.poll().unwrap(), Some(expected));
    assert_eq!(poller.status().channel_depth, 0);
    drop(sender);
    assert_eq!(
        poller.poll_with_time().unwrap_err(),
        "open-interest worker disconnected"
    );
}
#[test]
fn full_queue_cannot_replace_original_evidence_with_a_later_sample() {
    let (poller, sender) = queue();
    assert!(!publish_sample(
        &sender,
        parsed(true),
        &poller.depth,
        &poller.high_water,
        1
    ));
    assert!(publish_sample(
        &sender,
        parsed(false),
        &poller.depth,
        &poller.high_water,
        1
    ));
    assert_eq!(
        (
            poller.status().channel_depth,
            poller.status().channel_high_water
        ),
        (1, 1)
    );
    let (event, proof) = poller.poll_with_time().unwrap().unwrap().into_parts();
    assert_eq!(
        proof.basis_for_open_interest(&event),
        Some(SourceTimeBasis::Provider)
    );
    assert_eq!(poller.status().channel_depth, 0);
}
#[test]
fn old_provenance_helper_has_exact_event_semantics() {
    let raw = r#"{"symbol":"BTCUSDT","openInterest":"12.5","time":1000}"#;
    let provenance = SourceProvenanceAuthority::new(3, 5);
    let plain = super::super::parse_sample_with_provenance(
        raw,
        1_000_000,
        17,
        1_000_000,
        Some(1),
        false,
        &provenance,
    )
    .unwrap();
    assert_eq!(parsed(true).into_event(), plain);
}
