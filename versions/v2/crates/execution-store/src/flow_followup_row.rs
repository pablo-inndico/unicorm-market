//! The row of one fusion proposal's first hour (`entry-flow::followup`).
use std::fmt::Write as _;
use v2_entry_flow::{Followup, MARKS_MIN, Origin, WallOutcome, WallTrigger};

use crate::flow_rows::Row;

/// `;key=value` for a known value; nothing for an unknown one.
fn put(detail: &mut String, key: &str, value: Option<f64>) {
    if let Some(value) = value.filter(|v| v.is_finite()) {
        let _ = write!(detail, ";{key}={value}");
    }
}

const fn way(direction: v2_entry_signals::Direction) -> &'static str {
    match direction {
        v2_entry_signals::Direction::Up => "long",
        v2_entry_signals::Direction::Down => "short",
    }
}

/// Keyed by the instant it was entered at: a proposal's joins its candidate
/// row; a wall entry's is the push that decided it.
pub(crate) fn followup(done: &Followup) -> Row {
    let mut detail = format!("mid={}", done.mid);
    let source = match done.origin {
        Origin::Proposal => "fusion",
        Origin::Wall(entry) => {
            let outcome = match entry.outcome {
                WallOutcome::Gives => "gives",
                WallOutcome::Absorbs => "absorbs",
            };
            let _ = write!(
                detail,
                ";wall={outcome};trigger={};intended={};waited_s={}",
                match entry.trigger {
                    WallTrigger::Fusion => "fusion",
                    WallTrigger::Thesis => "thesis",
                    WallTrigger::Push => "push",
                    WallTrigger::Pullback => "pullback",
                },
                way(entry.intended),
                entry.waited_us / 1_000_000
            );
            "wall"
        }
    };
    for (minutes, value) in MARKS_MIN.iter().zip(done.returns_bps) {
        put(&mut detail, &format!("ret_{minutes}m_bps"), value);
    }
    let _ = write!(
        detail,
        ";best_bps={};best_after_s={};worst_bps={};worst_after_s={};cut={}",
        done.best_bps,
        done.best_after_us / 1_000_000,
        done.worst_bps,
        done.worst_after_us / 1_000_000,
        u8::from(done.cut)
    );
    let _ = write!(
        detail,
        ";exit_target_bps={};worst_before_exit_bps={}",
        done.exit_target_bps, done.worst_before_exit_bps
    );
    if let Some(after) = done.exit_after_us {
        let _ = write!(detail, ";exit_after_s={}", after / 1_000_000);
    }
    let picture = &done.picture;
    for (key, value) in [
        ("range_position", picture.range_position),
        ("run_sigmas", picture.run_sigmas),
        ("usual_move_bps", picture.usual_move_bps),
        ("stretch", picture.stretch),
        ("volume_ratio", picture.volume_ratio),
        ("approach_bps", picture.approach_bps),
        ("approach_change_bps", picture.approach_change_bps),
        ("liquidation_imbalance", picture.liquidation_imbalance),
        ("basis_bps", picture.basis_bps),
        ("context_scale", picture.context_scale),
        ("ceiling_bps", done.ceiling_bps),
        ("floor_bps", done.floor_bps),
    ] {
        put(&mut detail, key, value);
    }
    if let Some(direction) = done.continues {
        let _ = write!(detail, ";continues={}", way(direction));
    }
    if let Some(push) = done.push {
        let _ = write!(detail, ";push_from={}", push.from);
        put(&mut detail, "push_rate", Some(push.push_rate));
        put(&mut detail, "push_depth_quote", push.depth_quote);
        put(&mut detail, "push_refill", push.refill_ratio);
    }
    (
        done.at_us,
        "followup",
        source,
        way(done.side),
        if done.cut { "Cut" } else { "Followed" }.to_owned(),
        String::new(),
        detail,
    )
}
