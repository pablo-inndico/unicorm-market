//! Fixed-size, same-tick driver diagnostics; no runtime or scheduling behavior.
use std::sync::Arc;
use v2_runtime_core::SharedSettingsSnapshot;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Point {
    pub wall_us: u64,
    pub cpu_us: Option<u64>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Previous {
    pub tick: u64,
    pub begin: Point,
    pub end: Point,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Sample {
    pub tick: u64,
    pub deadline_us: u64,
    pub previous: Option<Previous>,
    pub before_sleep: Point,
    pub after_sleep: Point,
    pub emit_begin: Point,
    pub emit_end: Point,
    pub peer_begin: Point,
    pub peer_end: Point,
    pub slept: bool,
    pub emitted: u64,
    pub deferrals: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Span {
    pub wall_us: u64,
    pub cpu_us: Option<u64>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Record {
    pub raw: Sample,
    pub wake_late_us: u64,
    pub presleep_late_us: u64,
    pub previous_work: Option<Span>,
    pub sleep: Span,
    pub emission: Span,
    pub peer: Span,
    pub active_cpu_us: Option<u64>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Fault {
    Settings,
    Sequence,
    Previous,
    Clock,
    CpuClock,
    EarlyWake,
    Overflow,
}
/// Maxima ranks: wake, presleep, previous work, emission, peer, active CPU.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Summary {
    pub settings_identity: (u64, u64),
    pub records: u64,
    pub emitted: u64,
    pub deferrals: u64,
    pub missing_cpu: bool,
    pub first: Option<Record>,
    pub last: Option<Record>,
    pub worst: [Option<Record>; 6],
}
pub(crate) struct State {
    pub settings: SharedSettingsSnapshot,
    pub summary: Summary,
    pub fault: Option<Fault>,
    next_tick: u64,
    previous: Option<Previous>,
}
impl State {
    pub(crate) fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            summary: Summary {
                settings_identity: (settings.revision(), settings.fingerprint()),
                records: 0,
                emitted: 0,
                deferrals: 0,
                missing_cpu: false,
                first: None,
                last: None,
                worst: [None; 6],
            },
            settings,
            fault: None,
            next_tick: 0,
            previous: None,
        }
    }
    pub(crate) fn previous(&self) -> Option<Previous> {
        self.previous
    }
    pub(crate) fn record(
        &mut self,
        settings: &SharedSettingsSnapshot,
        input: Sample,
    ) -> Result<Record, Fault> {
        if let Some(fault) = self.fault {
            return Err(fault);
        }
        let checked = (|| {
            if !Arc::ptr_eq(&self.settings, settings) {
                return Err(Fault::Settings);
            }
            if input.tick != self.next_tick {
                return Err(Fault::Sequence);
            }
            if input.previous != self.previous {
                return Err(Fault::Previous);
            }
            let points = [
                input.before_sleep,
                input.after_sleep,
                input.emit_begin,
                input.emit_end,
                input.peer_begin,
                input.peer_end,
            ];
            if let Some(previous) = input.previous {
                between(previous.end, input.before_sleep)?;
            }
            for pair in points.windows(2) {
                between(pair[0], pair[1])?;
            }
            let mut prior_cpu = input.previous.and_then(|p| p.end.cpu_us);
            for point in points {
                if let Some(cpu) = point.cpu_us {
                    if prior_cpu.is_some_and(|prior| cpu < prior) {
                        return Err(Fault::CpuClock);
                    }
                    prior_cpu = Some(cpu);
                }
            }
            let wake_late_us = input
                .after_sleep
                .wall_us
                .checked_sub(input.deadline_us)
                .ok_or(Fault::EarlyWake)?;
            // A point before a valid deadline is on time, not missing data.
            let presleep_late_us = input.before_sleep.wall_us.saturating_sub(input.deadline_us);
            let record = Record {
                raw: input,
                wake_late_us,
                presleep_late_us,
                previous_work: input
                    .previous
                    .map(|p| between(p.begin, p.end))
                    .transpose()?,
                sleep: between(input.before_sleep, input.after_sleep)?,
                emission: between(input.emit_begin, input.emit_end)?,
                peer: between(input.peer_begin, input.peer_end)?,
                active_cpu_us: between(input.after_sleep, input.peer_end)?.cpu_us,
            };
            Ok((
                record,
                self.next_tick.checked_add(1).ok_or(Fault::Overflow)?,
                self.summary.records.checked_add(1).ok_or(Fault::Overflow)?,
                self.summary
                    .emitted
                    .checked_add(input.emitted)
                    .ok_or(Fault::Overflow)?,
                self.summary
                    .deferrals
                    .checked_add(input.deferrals)
                    .ok_or(Fault::Overflow)?,
            ))
        })();
        let (record, next, records, emitted, deferrals) = match checked {
            Ok(value) => value,
            Err(fault) => {
                self.fault = Some(fault);
                return Err(fault);
            }
        };
        self.summary.records = records;
        self.summary.emitted = emitted;
        self.summary.deferrals = deferrals;
        self.summary.missing_cpu |= [
            input.before_sleep,
            input.after_sleep,
            input.emit_begin,
            input.emit_end,
            input.peer_begin,
            input.peer_end,
        ]
        .iter()
        .any(|p| p.cpu_us.is_none());
        self.summary.first.get_or_insert(record);
        self.summary.last = Some(record);
        for (rank, score) in record.scores().into_iter().enumerate() {
            if let Some(score) = score {
                if self.summary.worst[rank]
                    .is_none_or(|old| old.scores()[rank].is_none_or(|old| score > old))
                {
                    self.summary.worst[rank] = Some(record);
                }
            }
        }
        self.previous = Some(Previous {
            tick: input.tick,
            begin: input.after_sleep,
            end: input.peer_end,
        });
        self.next_tick = next;
        Ok(record)
    }
}
fn between(begin: Point, end: Point) -> Result<Span, Fault> {
    Ok(Span {
        wall_us: end.wall_us.checked_sub(begin.wall_us).ok_or(Fault::Clock)?,
        cpu_us: match (begin.cpu_us, end.cpu_us) {
            (Some(a), Some(b)) => Some(b.checked_sub(a).ok_or(Fault::CpuClock)?),
            _ => None,
        },
    })
}
impl Record {
    fn scores(self) -> [Option<u64>; 6] {
        [
            Some(self.wake_late_us),
            Some(self.presleep_late_us),
            self.previous_work.map(|p| p.wall_us),
            Some(self.emission.wall_us),
            Some(self.peer.wall_us),
            self.active_cpu_us,
        ]
    }
}
#[path = "driver/spec.rs"]
mod spec;
