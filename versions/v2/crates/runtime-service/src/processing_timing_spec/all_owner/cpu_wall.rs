//! Fixed test-only pairs; literal body timing remains the acceptance authority.
use super::super::actual_owner::cpu_now;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ClockIssue {
    Missing,
    Regressed,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Pair {
    wall_us: u64,
    cpu_us: Option<u64>,
    issue: Option<ClockIssue>,
}
impl Pair {
    fn between(wall_us: u64, begin: Option<u64>, end: Option<u64>) -> Self {
        let (cpu_us, issue) = match begin.zip(end) {
            None => (None, Some(ClockIssue::Missing)),
            Some((begin, end)) => match end.checked_sub(begin) {
                Some(cpu) => (Some(cpu), None),
                None => (None, Some(ClockIssue::Regressed)),
            },
        };
        Self {
            wall_us,
            cpu_us,
            issue,
        }
    }
}
pub(super) struct Start {
    wall: Instant,
    cpu_us: Option<u64>,
}
impl Start {
    pub fn now() -> Self {
        Self {
            wall: Instant::now(),
            cpu_us: cpu_now(),
        }
    }
    pub fn finish(self) -> Pair {
        let end = cpu_now();
        Pair::between(self.wall.elapsed().as_micros() as u64, self.cpu_us, end)
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Sample {
    pub ordinal: u64,
    pub literal_wall_us: u64,
    pub pair: Pair,
    pub early: bool,
}
impl Sample {
    fn json(self) -> serde_json::Value {
        serde_json::json!({"owner_family_ordinal":self.ordinal,
            "literal_wall_us":self.literal_wall_us,"paired_wall_us":self.pair.wall_us,
            "paired_cpu_us":self.pair.cpu_us,"early":self.early})
    }
}
#[derive(Default)]
pub(super) struct Tracker {
    start: Option<Start>,
    ended: Option<Pair>,
    pub count: u64,
    pub missing: u64,
    pub regressed: u64,
    pub invalid: u64,
    pub worst_literal: Option<Sample>,
    worst_wall: Option<Sample>,
    worst_cpu: Option<Sample>,
}
impl Tracker {
    pub fn begin(&mut self) {
        if self.start.is_some() || self.ended.is_some() {
            self.invalid += 1;
        }
        self.start = Some(Start::now());
    }
    pub fn end(&mut self) {
        let Some(start) = self.start.take() else {
            self.invalid += 1;
            return;
        };
        if self.ended.replace(start.finish()).is_some() {
            self.invalid += 1;
        }
    }
    pub fn complete(&mut self, ordinal: u64, literal_wall_us: u64, early: bool) {
        if self.start.is_some() {
            self.invalid += 1;
        }
        let Some(pair) = self.ended.take() else {
            self.invalid += 1;
            return;
        };
        self.record(ordinal, literal_wall_us, early, pair);
    }
    pub fn record(&mut self, ordinal: u64, literal_wall_us: u64, early: bool, pair: Pair) {
        self.count += 1;
        self.missing += u64::from(pair.issue == Some(ClockIssue::Missing));
        self.regressed += u64::from(pair.issue == Some(ClockIssue::Regressed));
        let sample = Sample {
            ordinal,
            literal_wall_us,
            pair,
            early,
        };
        if self
            .worst_literal
            .is_none_or(|s| literal_wall_us > s.literal_wall_us)
        {
            self.worst_literal = Some(sample);
        }
        if self
            .worst_wall
            .is_none_or(|s| pair.wall_us > s.pair.wall_us)
        {
            self.worst_wall = Some(sample);
        }
        if pair
            .cpu_us
            .is_some_and(|cpu| self.worst_cpu.is_none_or(|s| Some(cpu) > s.pair.cpu_us))
        {
            self.worst_cpu = Some(sample);
        }
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"count":self.count,"missing_cpu":self.missing,
            "regressed_cpu":self.regressed,"invalid_pairing":self.invalid,
            "interval":"paired_body_bookends_not_a_substitute_for_literal_wall_gate",
            "worst_literal":self.worst_literal.map(Sample::json),
            "worst_paired_wall":self.worst_wall.map(Sample::json),
            "worst_cpu":self.worst_cpu.map(Sample::json)})
    }
}

#[path = "cpu_wall_spec.rs"]
mod spec;
