//! A fusion proposal's first hour is kept under its proposal instant with
//! the readings it was made in.
use v2_direction_host::Picture;
use v2_entry_flow::{FlowRecord, Followups, Instant};
use v2_entry_signals::Direction;

use crate::FlowSink;
use crate::flow_log_spec::log;

const MINUTE: u64 = 60_000_000;
const T0: u64 = 20_796 * 86_400_000_000;

#[test]
fn the_followup_row_joins_its_proposal_and_names_every_reading() {
    let instant = Instant {
        at_us: T0,
        side: Some(Direction::Down),
        ceiling_bps: None,
        floor_bps: Some(6.0),
        channel: None,
        strength: 0.7,
        settings_fingerprint: 0,
        push: None,
        continues: Some(Direction::Down),
        picture: Picture {
            range_position: Some(0.04),
            run_sigmas: Some(-1.8),
            usual_move_bps: Some(32.0),
            volume_ratio: Some(2.1),
            ..Picture::default()
        },
    };
    let mut followups = Followups::new(5 * MINUTE);
    followups.open(&instant, Direction::Down, 100.0);
    for minute in 1..=60 {
        let mid = 100.0 * (1.0 + minute as f64 / 10_000.0);
        for done in followups.advance(T0 + minute * MINUTE, Some(mid)) {
            let mut log = log(3);
            log.append(&FlowRecord::Followed(Box::new(done))).unwrap();
            let rows = log.rows().unwrap();
            let row = &rows[0];
            assert_eq!((row.at_us, row.kind.as_str()), (T0, "followup"));
            assert_eq!(
                (row.source.as_str(), row.side.as_str()),
                ("fusion", "short")
            );
            assert_eq!(row.verdict, "Followed");
            for key in [
                ";ret_5m_bps=-",
                ";ret_60m_bps=-",
                ";worst_after_s=3600;",
                ";cut=0",
                ";range_position=0.04",
                ";run_sigmas=-1.8",
                ";usual_move_bps=32",
                ";volume_ratio=2.1",
                ";floor_bps=6",
                ";continues=short",
            ] {
                assert!(row.detail.contains(key), "{key} in {}", row.detail);
            }
            assert!(!row.detail.contains("ceiling_bps"), "{}", row.detail);
            return;
        }
    }
    panic!("the hour never ended");
}
