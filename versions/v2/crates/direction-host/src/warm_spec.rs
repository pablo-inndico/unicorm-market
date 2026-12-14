//! A restart resumes the slow memory of the state instead of waiting
//! for it again, and refuses a memory that is not this market's now.
use crate::fixtures::{SECOND, T0, settings, stream};
use crate::{Cold, RollingState, Warmth};

fn warmed(seconds: u64) -> RollingState {
    let keys = settings("");
    let mut state = RollingState::new(&keys);
    for (event, market) in stream(1.0, seconds, 0.000_05, (9.0, 1.0)) {
        state.apply(&event, &market);
    }
    state
}

#[test]
fn the_encoding_reads_back_exactly_and_refuses_anything_else() {
    let warmth = warmed(300).warmth();
    assert!(
        warmth.samples.len() > 250 && !warmth.bars.is_empty(),
        "{}",
        warmth.samples.len()
    );
    let bytes = warmth.encode();
    assert_eq!(Warmth::decode(&bytes), Some(warmth.clone()));
    assert_eq!(Warmth::decode(&bytes[..bytes.len() - 1]), None, "truncated");
    let mut longer = bytes.clone();
    longer.push(0);
    assert_eq!(Warmth::decode(&longer), None, "bytes to spare");
    assert_eq!(Warmth::decode(b"not a warmth"), None);
}

#[test]
fn a_resumed_state_reads_the_history_of_the_one_it_replaces() {
    let old = warmed(300);
    let newest = old.grid().newest().unwrap();
    let mut new = RollingState::new(&settings(""));
    let now = newest.at_us + 20 * SECOND;
    assert_eq!(new.resume(old.warmth(), now, 60 * SECOND), Ok(()));
    assert_eq!(new.grid().len(), old.grid().len());
    assert_eq!(new.age_us(now), old.age_us(now));
    assert_eq!(
        new.grid().span(now, 240 * SECOND),
        old.grid().span(now, 240 * SECOND)
    );
    // The totals go on: a trade after the restart adds to them.
    let resumed = new.grid().now(now);
    assert_eq!(resumed.flow, newest.flow);
    assert_eq!(resumed.book, None, "the book is unknown until seen again");
}

#[test]
fn a_stale_foreign_or_late_warmth_is_refused() {
    let old = warmed(120);
    let newest = old.grid().newest().unwrap().at_us;
    let fresh = || RollingState::new(&settings(""));
    assert_eq!(
        fresh().resume(old.warmth(), newest + 61 * SECOND, 60 * SECOND),
        Err(Cold::Stale)
    );
    let other = Warmth {
        step_us: 2 * SECOND,
        ..old.warmth()
    };
    assert_eq!(
        fresh().resume(other, newest, 60 * SECOND),
        Err(Cold::OtherStep)
    );
    assert_eq!(
        fresh().resume(
            Warmth {
                step_us: SECOND,
                ..Warmth::default()
            },
            T0,
            SECOND
        ),
        Err(Cold::Empty)
    );
    let mut taken = warmed(10);
    assert_eq!(
        taken.resume(old.warmth(), newest, 60 * SECOND),
        Err(Cold::NotEmpty)
    );
}
