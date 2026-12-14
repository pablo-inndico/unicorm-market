//! A capped report page over actual decision and observation records.
use super::support::{CHAIN_LOG, OP, Run};
use v2_entry_flow::{Book, Direction, FlowRecord, Instant, LedgerStart, Source};
use v2_execution_store::{FlowSink, SqliteFlowLog};
use v2_operation_settings::OperationCandidate;
use v2_runtime_core::{BookLevel, MICROS_PER_SECOND};

#[test]
fn a_truncated_cli_page_keeps_pending_placements_and_counts_orphan_terminals() {
    let run = Run::new();
    let op = OperationCandidate::parse(OP).unwrap().accept(1).unwrap();
    let warmup = op.barriers.min_span_secs;
    let spacing = op.cadence.spacing_secs;
    let mut flow = v2_entry_flow::start(op, 0, None, &LedgerStart::fresh())
        .unwrap()
        .unwrap();
    let mut log = SqliteFlowLog::open(&run.folder.join(CHAIN_LOG), run.fp).unwrap();
    // Eighteen taker placements, seventeen resolutions. Only the last decision
    // has a resting touch; its order is pending when the report is read.
    let last_decision = warmup + 17 * spacing;
    for second in 0..=last_decision {
        let step = second.saturating_sub(warmup);
        let at_us = second * MICROS_PER_SECOND;
        let mid = if second < warmup {
            100.0 + (second % 2) as f64 * 0.001
        } else {
            100.0 + (step / spacing % 2) as f64 * 2.0
        };
        let touch = [BookLevel {
            price: mid - 0.01,
            quantity: 1.0,
        }];
        let book = Book {
            mid,
            spread_bps: 1.,
            age_us: 0,
            bids: if second == last_decision { &touch } else { &[] },
            asks: &[],
        };
        let mut records = flow.observe(at_us, Some(&book));
        if second >= warmup && step % spacing == 0 {
            records.extend(flow.decide(
                &Instant {
                    at_us,
                    side: Some(Direction::Up),
                    ceiling_bps: None,
                    floor_bps: None,
                    channel: None,
                    strength: 0.0,
                    settings_fingerprint: run.fp,
                },
                &book,
            ));
        }
        for record in records {
            if matches!(&record, FlowRecord::Candidate(c) if c.source == Source::Fusion)
                || matches!(&record, FlowRecord::Resolved(p) if p.source == Source::Fusion)
                || matches!(&record, FlowRecord::Passive(p) if p.order.source == Source::Fusion)
            {
                log.append(&record).unwrap();
            }
        }
    }
    let text = run.text();
    for expected in [
        "rows=32 ids=4..35 high_water_id=35",
        "Returned row counts candidate=16 resolved=16",
        "taker    placement_rows=16 pending_or_unobserved=1 terminal_rows=16 orphan_terminals=1 candidate_placement_unknown=0",
        "passive  placement_rows=1 pending_or_unobserved=1 terminal_rows=0 orphan_terminals=0 candidate_placement_unknown=0 observed_fills=0 observed_nonfills=0",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}
