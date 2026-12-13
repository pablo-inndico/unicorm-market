//! Each definition of the channel reading, on series built by hand.
use super::*;
use v2_operation_settings::ChannelSettings;

const STEP: u64 = 1_000_000;
const W: u64 = 600_000_000;
/// 03:00 UTC: no scheduled hot window.
const QUIET_US: u64 = 3 * 3_600_000_000;

fn settings() -> ChannelSettings {
    ChannelSettings {
        enabled: true,
        ..ChannelSettings::default()
    }
}

/// A triangle wave between `low` and `high` with `period` steps, for
/// `steps` steps: price swings edge to edge.
fn swings(low: f64, high: f64, period: usize, steps: usize) -> Vec<f64> {
    (0..steps)
        .map(|i| {
            let phase = (i % period) as f64 / period as f64;
            let up = if phase < 0.5 {
                phase * 2.0
            } else {
                2.0 - phase * 2.0
            };
            low + (high - low) * up
        })
        .collect()
}

fn read(mids: &[f64]) -> ChannelReading {
    read_at(mids, QUIET_US)
}

fn read_at(mids: &[f64], now_us: u64) -> ChannelReading {
    let input = ChannelInput {
        mids,
        step_us: STEP,
        now_us,
    };
    channel(&input, W, &settings()).expect("enough history")
}

/// 40 minutes of 1 s mids: the outer window at the defaults.
const OUTER: usize = 2_400;

#[test]
fn a_range_touched_twice_on_each_edge_is_an_intact_channel() {
    // 20 bps around 50_000, one swing every 4 minutes.
    let mids = swings(50_000.0, 50_100.0, 240, OUTER + 1);
    let reading = read(&mids);
    let ChannelState::Intact(channel) = reading.state else {
        panic!("{:?}", reading.state)
    };
    assert!((channel.width_bps - 20.0).abs() < 0.1);
    assert!(channel.low_touches >= 2 && channel.high_touches >= 2);
    // The edge band is 15 % of the width: 3 bps.
    assert!((channel.band_bps - 3.0).abs() < 0.1);
    assert_eq!(reading.hot, Hot::Calm);
}

#[test]
fn a_channel_narrower_than_the_minimum_is_no_channel() {
    let mids = swings(50_000.0, 50_050.0, 240, OUTER + 1);
    assert_eq!(read(&mids).state, ChannelState::None(NoChannel::TooNarrow));
}

#[test]
fn one_visit_of_an_edge_is_not_enough_touches() {
    // One slow swing in ten minutes: down to the low, up to the high,
    // back to the middle; each edge seen once.
    let mut mids = swings(50_000.0, 50_100.0, 240, OUTER + 1 - 600);
    let path = |from: f64, to: f64, steps: usize| {
        (0..steps).map(move |i| from + (to - from) * i as f64 / steps as f64)
    };
    mids.extend(path(50_050.0, 50_000.0, 100));
    mids.extend(path(50_000.0, 50_100.0, 200));
    mids.extend(path(50_100.0, 50_050.0, 100));
    mids.extend(path(50_050.0, 50_050.0, 200));
    assert_eq!(
        read(&mids).state,
        ChannelState::None(NoChannel::TooFewTouches)
    );
}

#[test]
fn a_channel_half_as_wide_as_the_window_before_it_is_a_squeeze() {
    let mut mids = swings(50_000.0, 50_150.0, 240, OUTER + 1 - 600);
    mids.extend(swings(50_000.0, 50_070.0, 120, 600));
    assert!(matches!(read(&mids).state, ChannelState::Squeezed(_)));
}

#[test]
fn leaving_the_channel_of_a_minute_ago_is_a_break_with_its_side_and_the_outer_channel() {
    let mut mids = swings(50_000.0, 50_100.0, 240, OUTER + 1 - 30);
    // Thirty seconds above the old high by more than its band.
    mids.extend(std::iter::repeat_n(50_140.0, 30));
    let reading = read(&mids);
    let ChannelState::Broken { side, .. } = reading.state else {
        panic!("{:?}", reading.state)
    };
    assert_eq!(side, Direction::Up);
    let outer = reading.outer;
    assert_eq!((outer.low, outer.high), (50_000.0, 50_140.0));
}

#[test]
fn the_edge_vote_points_to_the_far_edge_and_grows_with_touches() {
    let mids = swings(50_000.0, 50_100.0, 240, OUTER + 1);
    let reading = read(&mids);
    let at_low = reading.edge_vote(50_001.0);
    let at_high = reading.edge_vote(50_099.0);
    assert!(at_low > 0.0 && at_high < 0.0);
    assert!((at_low + at_high).abs() < 0.2);
    // In the middle there is no rebound to take.
    assert_eq!(reading.edge_vote(50_050.0), 0.0);
}

#[test]
fn a_squeezed_broken_or_hot_channel_never_votes() {
    let mut squeezed = swings(50_000.0, 50_150.0, 240, OUTER + 1 - 600);
    squeezed.extend(swings(50_000.0, 50_070.0, 120, 600));
    assert_eq!(read(&squeezed).edge_vote(50_001.0), 0.0);
    let mids = swings(50_000.0, 50_100.0, 240, OUTER + 1);
    // 14:30 UTC: the US cash open.
    let open = read_at(&mids, 14 * 3_600_000_000 + 30 * 60_000_000);
    assert_eq!(open.hot, Hot::Scheduled);
    assert_eq!(open.edge_vote(50_001.0), 0.0);
}

#[test]
fn a_jump_in_short_volatility_is_a_burst() {
    let mut mids = swings(50_000.0, 50_100.0, 240, OUTER + 1 - 60);
    // The last minute swings 10 bps every two seconds.
    mids.extend((0..60).map(|i| if i % 2 == 0 { 50_000.0 } else { 50_050.0 }));
    assert_eq!(read(&mids).hot, Hot::Burst);
}

#[test]
fn too_little_history_reads_nothing() {
    let mids = swings(50_000.0, 50_100.0, 240, 600);
    let input = ChannelInput {
        mids: &mids,
        step_us: STEP,
        now_us: QUIET_US,
    };
    assert_eq!(channel(&input, W, &settings()), None);
}

/// `swings` riding a straight line that moves `drift` per step.
fn leaning(low: f64, high: f64, period: usize, steps: usize, drift: f64) -> Vec<f64> {
    let mut mids = swings(low, high, period, steps);
    for (i, mid) in mids.iter_mut().enumerate() {
        *mid += drift * i as f64;
    }
    mids
}

#[test]
fn a_rising_channel_is_read_along_its_slope_not_as_its_whole_range() {
    // 20 bps swings on a rise of 60 bps per ten minutes.
    let mids = leaning(50_000.0, 50_100.0, 240, OUTER + 1, 0.5);
    let reading = read(&mids);
    let ChannelState::Intact(channel) = reading.state else {
        panic!("{:?}", reading.state)
    };
    assert!(
        (channel.width_bps - 20.0).abs() < 1.5,
        "{}",
        channel.width_bps
    );
    assert_eq!(channel.lean, Some(Direction::Up));
    assert_eq!(reading.outer_lean, Some(Direction::Up));
    // Its edges stand where the line is now, not at the window's extremes.
    let newest = *mids.last().unwrap();
    assert!(channel.edges.low < newest && newest < channel.edges.high + 1.0);
}

#[test]
fn a_leaning_channel_is_faded_at_neither_edge() {
    let mids = leaning(50_000.0, 50_100.0, 240, OUTER + 1, 0.5);
    let reading = read(&mids);
    let ChannelState::Intact(channel) = reading.state else {
        panic!("{:?}", reading.state)
    };
    assert_eq!(reading.edge_vote(channel.edges.low), 0.0);
    assert_eq!(reading.edge_vote(channel.edges.high), 0.0);
}

#[test]
fn a_flat_range_inside_a_falling_hour_is_not_bought_at_its_low() {
    // Thirty minutes of fall, then a flat range for the last ten.
    let mut mids = leaning(50_400.0, 50_500.0, 240, OUTER + 1 - 600, -0.25);
    let floor = mids.last().copied().unwrap() - 50.0;
    mids.extend(swings(floor, floor + 100.0, 240, 600));
    let reading = read(&mids);
    let ChannelState::Intact(channel) = reading.state else {
        panic!("{:?}", reading.state)
    };
    assert_eq!(channel.lean, None, "the last ten minutes are flat");
    assert_eq!(reading.outer_lean, Some(Direction::Down));
    assert_eq!(reading.edge_vote(channel.edges.low), 0.0);
    assert!(reading.edge_vote(channel.edges.high) < 0.0);
}
