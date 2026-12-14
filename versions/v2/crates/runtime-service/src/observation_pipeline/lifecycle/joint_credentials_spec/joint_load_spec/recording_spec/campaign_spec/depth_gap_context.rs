//! Cold first-failure evidence only; never persistence authority or hot state.
use v2_market_dataset::{DatasetRecord, LossRange};

struct Header {
    first: u64,
    last: u64,
    previous: Option<u64>,
    receive_us: u64,
    count: u64,
    stage: Option<String>,
    stage_truncated: bool,
}
impl Header {
    fn json(&self) -> serde_json::Value {
        serde_json::json!({"first":self.first,"last":self.last,"previous":self.previous,
            "receive_us":self.receive_us,"count":self.count,"stage":self.stage,
            "stage_truncated":self.stage_truncated})
    }
    fn from(row: &DatasetRecord) -> Self {
        Self {
            first: row.sequence_first,
            last: row.sequence,
            previous: row.previous_sequence,
            receive_us: row.receive_time_us,
            count: row.loss_count,
            stage: row
                .loss_stage
                .as_ref()
                .map(|s| s.chars().take(64).collect()),
            stage_truncated: row
                .loss_stage
                .as_ref()
                .is_some_and(|s| s.chars().count() > 64),
        }
    }
    fn distance(&self, gap: &LossRange) -> u64 {
        if self.last <= gap.after_sequence {
            gap.after_sequence.saturating_add(1) - self.last
        } else {
            self.first
                .saturating_sub(gap.before_sequence.saturating_sub(1))
        }
    }
}

#[derive(Default)]
pub(super) struct StageTotals {
    evidence_handoff: u64,
    evidence_context_handoff: u64,
    evidence_lineage_overflow: u64,
    other: u64,
}
impl StageTotals {
    pub(super) fn observe(&mut self, row: &DatasetRecord) {
        // Classification uses the original value, never a truncated display header.
        match row.loss_stage.as_deref() {
            Some("evidence-handoff") => self.evidence_handoff += row.loss_count,
            Some("evidence-context-handoff") => self.evidence_context_handoff += row.loss_count,
            Some("evidence-loss-lineage-overflow") => {
                self.evidence_lineage_overflow += row.loss_count
            }
            Some("recorder-handoff" | "recorder-loss-lineage-overflow") => {}
            _ => self.other += row.loss_count,
        }
    }
}

pub(super) struct GapEvidence {
    pub(super) gap: LossRange,
    segment_id: u64,
    normal_before: Option<Header>,
    normal_after: Option<Header>,
    local_losses: Vec<Header>,
    local_losses_truncated: bool,
    context_budget_exhausted: bool,
}
impl GapEvidence {
    pub(super) fn capture(
        segment_id: u64,
        gap: &LossRange,
        rows: &[DatasetRecord],
        headers: bool,
    ) -> Self {
        let mut out = Self {
            gap: gap.clone(),
            segment_id,
            normal_before: None,
            normal_after: None,
            local_losses: Vec::new(),
            local_losses_truncated: false,
            context_budget_exhausted: !headers,
        };
        if !headers {
            return out;
        }
        out.local_losses = Vec::with_capacity(4);
        for row in rows.iter().filter(|r| {
            r.source == gap.source
                && r.instrument == gap.instrument
                && r.event_family == gap.event_family
                && r.source_generation == gap.source_generation
        }) {
            if row.record_type == "normalized_market_event" && row.loss_count == 0 {
                if row.sequence <= gap.after_sequence
                    && out
                        .normal_before
                        .as_ref()
                        .is_none_or(|h| row.sequence > h.last)
                {
                    out.normal_before = Some(Header::from(row));
                }
                if row.sequence_first >= gap.before_sequence
                    && out
                        .normal_after
                        .as_ref()
                        .is_none_or(|h| row.sequence_first < h.first)
                {
                    out.normal_after = Some(Header::from(row));
                }
            } else if row.record_type == "loss_lineage" && row.loss_count > 0 {
                let next = Header::from(row);
                if out.local_losses.len() == 4 {
                    out.local_losses_truncated = true;
                    if next.distance(gap) >= out.local_losses.last().unwrap().distance(gap) {
                        continue;
                    }
                    out.local_losses.pop();
                }
                out.local_losses.push(next);
                out.local_losses
                    .sort_unstable_by_key(|h| (h.distance(gap), h.first, h.last));
            }
        }
        out
    }
    /// Preserve the original exact-coverage assertions; diagnostics never grant authority.
    pub(super) fn verify(
        &self,
        depth_losses: &std::collections::BTreeSet<(String, String, u64, u64)>,
        native: [u64; 3],
        upstream: &StageTotals,
    ) {
        let witness = self;
        let gap = &witness.gap;
        if gap.event_family != "depth"
            || gap.count
                != gap
                    .before_sequence
                    .saturating_sub(gap.after_sequence)
                    .saturating_sub(1)
        {
            witness.emit(None, native, upstream);
        }
        assert_eq!(gap.event_family, "depth");
        assert_eq!(gap.count, gap.before_sequence - gap.after_sequence - 1);
        for seq in gap.after_sequence + 1..gap.before_sequence {
            let exact = depth_losses.contains(&(
                gap.source.clone(),
                gap.instrument.clone(),
                gap.source_generation,
                seq,
            ));
            if !exact {
                witness.emit(Some(seq), native, upstream);
            }
            assert!(exact, "unexplained recorded depth gap {seq}");
        }
    }
    fn report(
        &self,
        missing: Option<u64>,
        native: [u64; 3],
        upstream: &StageTotals,
    ) -> serde_json::Value {
        serde_json::json!({"origin":"controlled-local/native-storage", "context":{
            "gap":self.gap,"segment_id":self.segment_id,
            "normal_before":self.normal_before.as_ref().map(Header::json),
            "normal_after":self.normal_after.as_ref().map(Header::json),
            "local_losses":self.local_losses.iter().map(Header::json).collect::<Vec<_>>(),
            "local_losses_truncated":self.local_losses_truncated,
            "context_budget_exhausted":self.context_budget_exhausted},
            "neighbor_scope":"originating segment and exact namespace only",
            "missing_sequence":missing, "exact_coverage":missing.map(|_| false),
            "native":{"D":native[0],"L":native[1],"O":native[2]},
            "upstream":{"evidence_handoff":upstream.evidence_handoff,
                "evidence_context_handoff":upstream.evidence_context_handoff,
                "evidence_lineage_overflow":upstream.evidence_lineage_overflow,"other":upstream.other},
            "limitation":"aggregate overflow does not identify this missing sequence"})
    }
    pub(super) fn emit(&self, missing: Option<u64>, native: [u64; 3], upstream: &StageTotals) {
        println!("JOINT_BASE_GAP {}", self.report(missing, native, upstream));
    }
}

#[cfg(test)]
mod spec {
    use super::*;
    #[test]
    fn balanced_overflow_never_waives_exact_coverage() {
        let c = GapEvidence::capture(9, &gap(), &[], true);
        let mut exact = std::collections::BTreeSet::new();
        let totals = StageTotals::default();
        assert!(std::panic::catch_unwind(|| c.verify(&exact, [1, 0, 1], &totals)).is_err());
        exact.insert((c.gap.source.clone(), c.gap.instrument.clone(), 7, 105));
        c.verify(&exact, [1, 1, 0], &totals);
    }
    fn row(sequence: u64, count: u64) -> DatasetRecord {
        let mut r = DatasetRecord::loss_marker("evidence-handoff", count, "BTCUSDT", 1000, 1, 1);
        r.source = "fixture-depth".into();
        r.event_family = "depth".into();
        r.source_generation = 7;
        r.sequence_first = sequence;
        r.sequence = sequence;
        r.previous_sequence = Some(sequence - 1);
        if count == 0 {
            r.record_type = "normalized_market_event".into();
            r.loss_stage = None;
        }
        r.payload_json = "DO_NOT_RETAIN_RAW_PAYLOAD".into();
        r
    }
    fn gap() -> LossRange {
        LossRange {
            source: "fixture-depth".into(),
            instrument: "BTCUSDT".into(),
            event_family: "depth".into(),
            source_generation: 7,
            after_sequence: 104,
            before_sequence: 106,
            stage: "source-sequence".into(),
            count: 1,
        }
    }
    #[test]
    fn neighbors_require_the_complete_namespace() {
        let mut wrong = row(104, 0);
        wrong.source_generation = 8;
        let mut other = row(106, 0);
        other.instrument = "ETHUSDT".into();
        let c = GapEvidence::capture(9, &gap(), &[row(103, 0), wrong, other, row(107, 0)], true);
        assert_eq!(c.normal_before.unwrap().last, 103);
        assert_eq!(c.normal_after.unwrap().first, 107);
    }
    #[test]
    fn loss_headers_are_bounded_near_the_gap_and_never_retain_payloads() {
        let rows: Vec<_> = (90..111)
            .map(|n| {
                let mut r = row(n, 1);
                r.loss_stage = Some("x".repeat(100));
                r
            })
            .collect();
        let c = GapEvidence::capture(9, &gap(), &rows, true);
        assert_eq!(c.local_losses.len(), 4);
        assert!(c.local_losses_truncated);
        assert_eq!(c.local_losses[0].first, 105);
        assert!(
            c.local_losses
                .iter()
                .all(|h| h.stage_truncated && h.stage.as_ref().unwrap().len() == 64)
        );
        let report = c
            .report(Some(105), [1, 0, 1], &StageTotals::default())
            .to_string();
        assert!(report.len() < 8192 && !report.contains("DO_NOT_RETAIN_RAW_PAYLOAD"));
    }
    #[test]
    fn budget_exhaustion_does_not_allocate_headers_or_change_stage_classification() {
        let mut long = row(105, 3);
        long.loss_stage = Some(format!("evidence-handoff{}", "x".repeat(80)));
        let c = GapEvidence::capture(9, &gap(), std::slice::from_ref(&long), false);
        assert!(
            c.context_budget_exhausted && c.normal_before.is_none() && c.normal_after.is_none()
        );
        assert_eq!(c.local_losses.capacity(), 0);
        let mut totals = StageTotals::default();
        totals.observe(&long);
        totals.observe(&row(105, 2));
        assert_eq!((totals.other, totals.evidence_handoff), (3, 2));
    }
}
