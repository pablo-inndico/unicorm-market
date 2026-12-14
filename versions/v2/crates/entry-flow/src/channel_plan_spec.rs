//! What the channel changes in a candidate's levels and its role.
use super::*;
use v2_entry_signals::pieces::ChannelAt;
use v2_entry_signals::{Channel, ChannelReading, ChannelState, Edges, Hot};

const LOW: f64 = 50_000.0;
const HIGH: f64 = 50_100.0;

fn keys() -> ChannelSettings {
    ChannelSettings {
        enabled: true,
        ..ChannelSettings::default()
    }
}

fn channel() -> Channel {
    Channel {
        edges: Edges {
            low: LOW,
            high: HIGH,
        },
        width_bps: 20.0,
        band_bps: 3.0,
        low_touches: 3,
        high_touches: 3,
        lean: None,
        slope: 0.0,
    }
}

fn at(state: ChannelState, mid: f64, hot: Hot) -> Option<ChannelAt> {
    let outer = Edges {
        low: 49_900.0,
        high: 50_300.0,
    };
    Some(ChannelAt {
        reading: ChannelReading {
            state,
            outer,
            outer_lean: None,
            hot,
        },
        mid,
    })
}

fn zones() -> Around {
    Around {
        ahead_bps: Some(40.0),
        behind_bps: Some(30.0),
    }
}

#[test]
fn a_long_at_the_low_edge_is_a_rebound_aiming_before_the_far_edge() {
    let mid = 50_005.0;
    let plan = channel_plan(
        Direction::Up,
        mid,
        at(ChannelState::Intact(channel()), mid, Hot::Calm),
        0.3,
        zones(),
        &keys(),
    );
    assert_eq!(plan.role, ChannelRole::Rebound);
    assert!(!plan.hot);
    // Far edge less its 15-unit band: 50_085, 16 bps above the mid.
    let ahead = plan.around.ahead_bps.unwrap();
    assert!((ahead - 80.0 / mid * 10_000.0).abs() < 1e-9, "{ahead}");
    // Beyond the near edge and its band: 50_000 - 15, 4 bps below.
    let behind = plan.around.behind_bps.unwrap();
    assert!((behind - 20.0 / mid * 10_000.0).abs() < 1e-9, "{behind}");
}

#[test]
fn a_strong_side_lets_the_target_pass_a_far_edge_that_gives_way() {
    let mid = 50_005.0;
    let plan = channel_plan(
        Direction::Up,
        mid,
        at(ChannelState::Intact(channel()), mid, Hot::Calm),
        0.7,
        zones(),
        &keys(),
    );
    assert_eq!(plan.role, ChannelRole::Rebound);
    // The zone ahead lies beyond the far edge: it still caps the target.
    assert_eq!(plan.around.ahead_bps, Some(40.0));
    let near = Around {
        ahead_bps: Some(10.0),
        ..zones()
    };
    let plan = channel_plan(
        Direction::Up,
        mid,
        at(ChannelState::Intact(channel()), mid, Hot::Calm),
        0.7,
        near,
        &keys(),
    );
    assert_eq!(
        plan.around.ahead_bps, None,
        "a zone inside the channel no longer caps it"
    );
}

#[test]
fn a_break_with_the_side_aims_at_the_outer_channel() {
    let mid = 50_130.0;
    let broken = ChannelState::Broken {
        side: Direction::Up,
        from: channel(),
    };
    let plan = channel_plan(
        Direction::Up,
        mid,
        at(broken, mid, Hot::Calm),
        0.6,
        zones(),
        &keys(),
    );
    assert_eq!(plan.role, ChannelRole::Breakout);
    let outer = (50_300.0 - mid) / mid * 10_000.0;
    assert!((plan.around.ahead_bps.unwrap() - outer).abs() < 1e-9);
    assert_eq!(plan.around.behind_bps, Some(30.0));
    // Against the break it is no channel trade.
    let plan = channel_plan(
        Direction::Down,
        mid,
        at(broken, mid, Hot::Calm),
        0.6,
        zones(),
        &keys(),
    );
    assert_eq!((plan.role, plan.around), (ChannelRole::None, zones()));
}

#[test]
fn the_middle_a_squeeze_a_hot_moment_or_no_channel_leave_the_zones_alone() {
    let edge = 50_005.0;
    for (state, mid, hot) in [
        (ChannelState::Intact(channel()), 50_050.0, Hot::Calm),
        (ChannelState::Squeezed(channel()), edge, Hot::Calm),
        (ChannelState::Intact(channel()), edge, Hot::Burst),
    ] {
        let plan = channel_plan(
            Direction::Up,
            mid,
            at(state, mid, hot),
            0.3,
            zones(),
            &keys(),
        );
        assert_eq!(
            (plan.role, plan.around),
            (ChannelRole::None, zones()),
            "{state:?} {hot:?}"
        );
        assert_eq!(plan.hot, hot != Hot::Calm);
    }
    let plan = channel_plan(Direction::Up, edge, None, 0.3, zones(), &keys());
    assert_eq!(
        (plan.role, plan.around, plan.hot),
        (ChannelRole::None, zones(), false)
    );
}
