//! The rows of the shadow position (`entry-flow::supervisor`): one when it
//! opens and one when it closes, both of kind `position`.
use std::fmt::Write as _;
use v2_entry_flow::{ExitReason, OpenTrigger, Readings, ShadowPosition, Supervised};
use v2_entry_signals::Direction;

use crate::flow_rows::Row;

const fn way(direction: Direction) -> &'static str {
    match direction {
        Direction::Up => "long",
        Direction::Down => "short",
    }
}

fn counts(detail: &mut String, position: &ShadowPosition) {
    let _ = write!(
        detail,
        ";stop_bps={};best_bps={};worst_bps={};reinforced={};contradicted={};notional_quote={}",
        position.stop_bps,
        position.best_bps,
        position.worst_bps,
        position.reinforced,
        position.contradicted,
        position.notional_quote
    );
}

fn put(detail: &mut String, key: &str, value: Option<f64>) {
    if let Some(value) = value.filter(|v| v.is_finite()) {
        let _ = write!(detail, ";{key}={value}");
    }
}

/// The readings of an instant, each key behind `prefix`.
fn readings(detail: &mut String, prefix: &str, seen: &Readings) {
    if let Some(push) = seen.push {
        let _ = write!(detail, ";{prefix}push_from={}", push.from);
        put(detail, &format!("{prefix}push_rate"), Some(push.push_rate));
        put(detail, &format!("{prefix}push_refill"), push.refill_ratio);
    }
    for (key, value) in [
        ("ceiling_bps", seen.ceiling_bps),
        ("floor_bps", seen.floor_bps),
        ("basis_bps", seen.basis_bps),
        ("liquidation_imbalance", seen.liquidation_imbalance),
        ("volume_ratio", seen.volume_ratio),
        ("range_position", seen.range_position),
    ] {
        put(detail, &format!("{prefix}{key}"), value);
    }
}

/// Why `position` opened, when it was told.
fn cause(detail: &mut String, position: &ShadowPosition) {
    let Some(cause) = position.cause else {
        return;
    };
    let trigger = match cause.trigger {
        OpenTrigger::Fusion => "fusion",
        OpenTrigger::Pullback => "pullback",
    };
    let _ = write!(detail, ";trigger={trigger}");
    put(detail, "ahead_rate", cause.ahead_rate);
    readings(detail, "", &cause.readings);
}

/// An opened row keyed at the entry; a closed row keyed at the exit,
/// whose `mid` is the exit midpoint.
pub(crate) fn supervised(record: &Supervised) -> Row {
    match record {
        Supervised::Opened(open) => {
            let mut detail = format!("mid={}", open.entry_mid);
            counts(&mut detail, open);
            cause(&mut detail, open);
            (
                open.opened_at_us,
                "position",
                "supervisor",
                way(open.side),
                "Opened".to_owned(),
                String::new(),
                detail,
            )
        }
        Supervised::Closed(close) => {
            let reason = match close.reason {
                ExitReason::Absorbed => "absorbed",
                ExitReason::BehindGave => "behind_gave",
                ExitReason::Stop => "stop",
                ExitReason::Deadline => "deadline",
            };
            let open = &close.position;
            let mut detail = format!(
                "mid={};entry_mid={};opened_at_us={};held_s={};result_bps={};reason={reason}",
                close.exit_mid,
                open.entry_mid,
                open.opened_at_us,
                close.closed_at_us.saturating_sub(open.opened_at_us) / 1_000_000,
                close.result_bps
            );
            counts(&mut detail, open);
            let _ = write!(
                detail,
                ";cost_bps={};net_bps={};net_quote={};gross_quote={};cost_quote={}",
                open.cost_bps,
                close.net_bps(),
                close.net_quote(),
                close.gross_quote(),
                close.cost_quote()
            );
            cause(&mut detail, open);
            readings(&mut detail, "exit_", &close.exit);
            (
                close.closed_at_us,
                "position",
                "supervisor",
                way(open.side),
                "Closed".to_owned(),
                String::new(),
                detail,
            )
        }
    }
}

#[cfg(test)]
mod spec {
    use super::supervised;
    use v2_entry_flow::{ExitReason, ShadowClose, ShadowPosition, Supervised};
    use v2_entry_signals::Direction;

    fn position() -> ShadowPosition {
        ShadowPosition {
            side: Direction::Down,
            opened_at_us: 10_000_000,
            entry_mid: 100.0,
            stop_bps: 40.0,
            best_bps: 31.0,
            worst_bps: -5.0,
            reinforced: 3,
            contradicted: 0,
            notional_quote: 5_000.0,
            cost_bps: 10.0,
            cause: None,
        }
    }

    #[test]
    fn the_open_and_the_close_are_rows_of_kind_position() {
        let opened = supervised(&Supervised::Opened(position()));
        assert_eq!(
            (opened.0, opened.1, opened.2, opened.3, opened.4.as_str()),
            (10_000_000, "position", "supervisor", "short", "Opened")
        );
        assert!(opened.6.starts_with("mid=100;stop_bps=40"));
        let closed = supervised(&Supervised::Closed(ShadowClose {
            position: position(),
            closed_at_us: 190_000_000,
            exit_mid: 99.7,
            result_bps: 30.0,
            reason: ExitReason::Absorbed,
            exit: v2_entry_flow::Readings::default(),
        }));
        assert_eq!((closed.0, closed.4.as_str()), (190_000_000, "Closed"));
        assert!(closed.6.starts_with(
            "mid=99.7;entry_mid=100;opened_at_us=10000000;held_s=180;result_bps=30;reason=absorbed"
        ));
        assert!(closed.6.ends_with(
            "reinforced=3;contradicted=0;notional_quote=5000;cost_bps=10;net_bps=20;net_quote=10;gross_quote=15;cost_quote=5"
        ));
    }

    #[test]
    fn the_cause_and_the_exit_push_are_kept() {
        let mut open = position();
        open.cause = Some(v2_entry_flow::Cause {
            trigger: v2_entry_flow::OpenTrigger::Pullback,
            readings: v2_entry_flow::Readings {
                floor_bps: Some(3.9),
                ..v2_entry_flow::Readings::default()
            },
            ahead_rate: Some(0.0),
        });
        let row = supervised(&Supervised::Opened(open));
        assert!(
            row.6
                .ends_with(";trigger=pullback;ahead_rate=0;floor_bps=3.9"),
            "{}",
            row.6
        );
    }
}
