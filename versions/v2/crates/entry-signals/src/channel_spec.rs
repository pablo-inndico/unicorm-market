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
    // One slow swing in ten minutes: each edge seen once.
    let mut mids = swings(50_000.0, 50_100.0, 240, OUTER + 1 - 600);
    mids.extend(swings(50_000.0, 50_100.0, 1_200, 600));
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
