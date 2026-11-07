use super::*;

#[test]
fn actual_atomic_slot_refuses_overwrite_at_every_payload_boundary() {
    for phase in 0..=4 {
        let slot = Slot::new();
        slot.write(1, [11, 22, 33, 0]);
        assert_eq!(slot.read(1), Some([11, 22, 33, 0]));
        assert_eq!(
            slot.read_observed(1, |point| {
                if point == phase {
                    slot.write(2, [55, 66, 77, 1]);
                }
            }),
            None,
            "overwrite accepted at actual payload boundary {phase}"
        );
    }
}

fn value(n: u64) -> Contribution {
    Contribution {
        receive_time_us: n,
        total_quantity: 1.0,
        rpi_quantity: Some(0.5),
        missing_provider_quantity: false,
    }
}
fn capture(r: &ContributionRing) -> Cursor {
    r.capture(Instant::now() + std::time::Duration::from_secs(2))
        .unwrap()
}

#[test]
fn actual_cursor_never_follows_wrap_or_reset_but_terminal_check_does_not_rescan_copied_tags() {
    let mut r = ContributionRing::new(1);
    r.push_back(value(1));
    let old = capture(&r);
    assert_eq!(old.read(0), Ok(value(1).words()));
    r.pop_front();
    r.push_back(value(2));
    assert_eq!(old.read(0), Err(ReadError::Overwritten));
    assert_eq!(
        old.validate(),
        Ok(()),
        "copied old rows can already be overwritten"
    );
    let reset = capture(&r);
    r.clear();
    r.push_back(value(3));
    assert_eq!(reset.validate(), Err(ReadError::Reset));
    assert_eq!(capture(&r).read(0), Ok(value(3).words()));
}

#[test]
fn actual_empty_cancel_expiry_owner_drop_and_exhaustion_are_input_independent() {
    let mut r = ContributionRing::new(2);
    let empty = capture(&r);
    assert_eq!(empty.validate(), Ok(()));
    assert_eq!(empty.read(0), Err(ReadError::OutOfRange));
    empty.cancel();
    assert_eq!(empty.validate(), Err(ReadError::Cancelled));
    let expired = r.capture(Instant::now()).unwrap();
    assert_eq!(expired.validate(), Err(ReadError::Expired));
    r.push_back(value(1));
    let old = capture(&r);
    r.next_ordinal = MAX_ORDINAL + 1;
    r.push_back(value(2));
    assert_eq!(old.validate(), Err(ReadError::Exhausted));
    r.clear();
    r.push_back(value(3));
    assert_eq!(r.pop_front().unwrap().words(), value(3).words());
    assert!(matches!(
        r.capture(Instant::now()),
        Err(ReadError::Exhausted)
    ));
    let fresh = r.clone();
    assert_eq!(capture(&fresh).validate(), Ok(()));
    let gone = capture(&fresh);
    drop(fresh);
    assert_eq!(gone.validate(), Err(ReadError::OwnerGone));
    let mut r = ContributionRing::new(1);
    let old = capture(&r);
    r.directory.control.reset.store(u64::MAX, Ordering::SeqCst);
    r.clear();
    r.push_back(value(9));
    assert_eq!(old.validate(), Err(ReadError::Exhausted));
    assert_eq!(r.pop_front().unwrap().words(), value(9).words());
}

#[test]
fn actual_slot_boxes_free_while_old_weak_directory_and_one_reader_survive() {
    let released = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let r = ContributionRing::with_pages(PAGE_SLOTS * 3, || {
        let mut page = Page::new();
        page.released_bytes = Some(released.clone());
        page
    });
    let old = capture(&r);
    let page = old.directory.pages[1].upgrade().unwrap();
    drop(r);
    assert_eq!(
        released.load(Ordering::SeqCst),
        2 * std::mem::size_of::<[Slot; PAGE_SLOTS]>()
    );
    assert_eq!(old.validate(), Err(ReadError::OwnerGone));
    assert!(old.directory.pages[0].upgrade().is_none());
    drop(page);
    assert_eq!(
        released.load(Ordering::SeqCst),
        3 * std::mem::size_of::<[Slot; PAGE_SLOTS]>()
    );
    assert_eq!(old.directory.pages.len(), 3);
}
