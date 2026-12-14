//! The rows of the shadow position (`entry-flow::supervisor`): one when it
//! opens and one when it closes, both of kind `position`.
use std::fmt::Write as _;
use v2_entry_flow::{ExitReason, ShadowPosition, Supervised};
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

/// An opened row keyed at the entry; a closed row keyed at the exit,
/// whose `mid` is the exit midpoint.
pub(crate) fn supervised(record: &Supervised) -> Row {
    match record {
        Supervised::Opened(open) => {
            let mut detail = format!("mid={}", open.entry_mid);
            counts(&mut detail, open);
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
                ";cost_bps={};net_bps={};net_quote={}",
                open.cost_bps,
                close.net_bps(),
                close.net_quote()
            );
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
        }));
        assert_eq!((closed.0, closed.4.as_str()), (190_000_000, "Closed"));
        assert!(closed.6.starts_with(
            "mid=99.7;entry_mid=100;opened_at_us=10000000;held_s=180;result_bps=30;reason=absorbed"
        ));
        assert!(closed.6.ends_with(
            "reinforced=3;contradicted=0;notional_quote=5000;cost_bps=10;net_bps=20;net_quote=10"
        ));
    }
}
