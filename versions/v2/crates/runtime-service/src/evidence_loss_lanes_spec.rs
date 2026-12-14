//! Local admission regressions: no network, worker, recording or time-based retry.
use super::*;
use crate::evidence_pipeline::EvidenceLossWorkItem;
use std::time::Instant;
use v2_market_dataset::DatasetLossAttribution;
use v2_runtime_core::{ContextAggregator, SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

fn settings(pair: &str) -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal(pair))
        .unwrap()
}
fn loss(settings: &SharedSettingsSnapshot, family: &str, seq: u64) -> QueuedLossWorkItem {
    QueuedLossWorkItem {
        item: EvidenceLossWorkItem {
            attribution: DatasetLossAttribution {
                stage: "evidence-handoff".into(),
                source: "binance-futures-depth".into(),
                instrument: settings.pair().as_str().into(),
                event_family: family.into(),
                source_generation: 7,
                first_sequence: seq,
                final_sequence: seq,
                previous_sequence: Some(seq - 1),
                count: 1,
                observed_at_us: 123_456,
                source_revision: settings.revision(),
                source_fingerprint: settings.fingerprint(),
            },
            context: ContextAggregator::from_settings(Some(Arc::clone(settings))).snapshot(),
            settings: Arc::clone(settings),
        },
        handed_off_at: Instant::now(),
        applied: false,
    }
}
fn receive(receiver: &LossReceiver) -> QueuedLossWorkItem {
    receiver
        .try_recv()
        .unwrap_or_else(|_| panic!("expected owned queued loss"))
}
fn accept(sender: &LossSender, item: QueuedLossWorkItem) {
    assert!(
        sender.try_send(item).is_ok(),
        "expected available loss slot"
    );
}

#[test]
fn reserved_depth_headroom_survives_trade_loss_flood() {
    let shared = settings("BTCUSDT");
    for capacity in [64, 4096] {
        let (sender, receiver) = loss_channel(capacity);
        let mut admitted = 0;
        for seq in 1..=capacity as u64 {
            admitted += usize::from(sender.try_send(loss(&shared, "trade", seq)).is_ok());
        }
        let depth = loss(&shared, "depth", 105);
        let handed_off_at = depth.handed_off_at;
        let expected = depth.item.attribution.clone();
        assert!(
            sender.try_send(depth).is_ok(),
            "general flood erased depth105 headroom"
        );
        assert_eq!(admitted, capacity - 32);
        for _ in 0..admitted {
            let _ = receive(&receiver);
        }
        let retained = receive(&receiver);
        assert_eq!(retained.item.attribution, expected);
        assert_eq!(retained.handed_off_at, handed_off_at);
        assert!(!retained.applied);
        assert!(Arc::ptr_eq(&retained.item.settings, &shared));
        assert_eq!(
            retained.item.context,
            ContextAggregator::from_settings(Some(shared.clone())).snapshot()
        );
        assert!(matches!(receiver.try_recv(), Err(TryRecvError::Empty)));
    }
    eprintln!(
        "loss_fifo_envelope_bytes={} original_item_bytes={} per_slot_delta={} quota_atomic_requested_bytes={}",
        std::mem::size_of::<Envelope>(),
        std::mem::size_of::<QueuedLossWorkItem>(),
        std::mem::size_of::<Envelope>() - std::mem::size_of::<QueuedLossWorkItem>(),
        std::mem::size_of::<AtomicUsize>() + 2 * std::mem::size_of::<usize>()
    );
    eprintln!(
        "loss_fifo_sender_bytes={} legacy_sender_bytes={} receiver_bytes={} legacy_receiver_bytes={}",
        std::mem::size_of::<LossSender>(),
        std::mem::size_of::<SyncSender<QueuedLossWorkItem>>(),
        std::mem::size_of::<LossReceiver>(),
        std::mem::size_of::<Receiver<QueuedLossWorkItem>>()
    );
}

#[test]
fn depth_can_fill_only_original_capacity_and_rejection_returns_same_owner() {
    let shared = settings("BTCUSDT");
    let (sender, receiver) = loss_channel(8);
    for seq in 1..=8 {
        accept(&sender, loss(&shared, "depth", seq));
    }
    let rejected = loss(&shared, "depth", 105);
    let TrySendError::Full(retained) = sender.try_send(rejected).err().unwrap() else {
        panic!("expected physical fullness")
    };
    assert_eq!(retained.item.attribution.final_sequence, 105);
    assert!(Arc::ptr_eq(&retained.item.settings, &shared));
    assert_eq!(receive(&receiver).item.attribution.final_sequence, 1);
    accept(&sender, retained);
    for seq in 2..=8 {
        assert_eq!(receive(&receiver).item.attribution.final_sequence, seq);
    }
    assert_eq!(receive(&receiver).item.attribution.final_sequence, 105);
    assert!(matches!(receiver.try_recv(), Err(TryRecvError::Empty)));
}

#[test]
fn fifo_preserves_old_and_new_full_settings_across_families() {
    let old = settings("BTCUSDT");
    let new = settings("ETHUSDT");
    let (sender, receiver) = loss_channel(8);
    accept(&sender, loss(&old, "trade", 101));
    accept(&sender, loss(&new, "depth", 102));
    accept(&sender, loss(&new, "trade", 103));
    for (seq, owner) in [(101, &old), (102, &new), (103, &new)] {
        let item = receive(&receiver);
        assert_eq!(item.item.attribution.final_sequence, seq);
        assert!(Arc::ptr_eq(&item.item.settings, owner));
    }
}

#[test]
fn continuous_general_refill_cannot_overtake_queued_depth() {
    let shared = settings("BTCUSDT");
    let (sender, receiver) = loss_channel(64);
    for seq in 1..=32 {
        accept(&sender, loss(&shared, "trade", seq));
    }
    accept(&sender, loss(&shared, "depth", 105));
    for seq in 1..=32 {
        assert_eq!(receive(&receiver).item.attribution.final_sequence, seq);
        accept(&sender.clone(), loss(&shared, "trade", 1000 + seq));
    }
    assert_eq!(receive(&receiver).item.attribution.final_sequence, 105);
    assert_eq!(sender.general.load(Ordering::Relaxed), 32);
    drop(receiver);
    assert_eq!(sender.general.load(Ordering::Relaxed), 0);
}

#[test]
fn receiver_drop_releases_permits_and_returns_disconnected_owned_items() {
    let shared = settings("BTCUSDT");
    let (sender, receiver) = loss_channel(8);
    for seq in 1..=4 {
        accept(&sender, loss(&shared, "trade", seq));
    }
    drop(receiver);
    assert_eq!(sender.general.load(Ordering::Relaxed), 0);
    for family in ["trade", "depth"] {
        let TrySendError::Disconnected(item) =
            sender.try_send(loss(&shared, family, 105)).err().unwrap()
        else {
            panic!("expected disconnected, not retry")
        };
        assert!(Arc::ptr_eq(&item.item.settings, &shared));
        assert_eq!(item.item.attribution.event_family, family);
        assert_eq!(sender.general.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn cloned_producers_share_quota_and_physical_rejection_releases_permit() {
    let shared = settings("BTCUSDT");
    let (sender, receiver) = loss_channel(8);
    let clone = sender.clone();
    for seq in 1..=4 {
        accept(&clone, loss(&shared, "trade", seq));
    }
    assert!(matches!(
        sender.try_send(loss(&shared, "trade", 105)),
        Err(TrySendError::Full(_))
    ));
    for seq in 5..=8 {
        accept(&sender, loss(&shared, "depth", seq));
    }
    assert_eq!(receive(&receiver).item.attribution.final_sequence, 1);
    accept(&clone, loss(&shared, "depth", 106));
    assert!(matches!(
        sender.try_send(loss(&shared, "trade", 107)),
        Err(TrySendError::Full(_))
    ));
    assert_eq!(
        sender.general.load(Ordering::Relaxed),
        3,
        "physical rejection leaked a general permit"
    );
    drop(receiver);
    assert_eq!(clone.general.load(Ordering::Relaxed), 0);
}
