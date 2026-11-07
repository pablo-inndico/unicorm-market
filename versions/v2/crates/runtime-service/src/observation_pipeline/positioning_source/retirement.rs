//! Fixed terminal diagnostic window, never a market-history recorder.
use super::*;
pub(super) const RETIREMENT_CAPACITY: usize = 98;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Disposition {
    Accepted,
    SettingsSuperseded,
    Failed(GlobalAccountRequestFailure),
    Refused(GlobalAccountOutputRefusal),
    Unknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct TerminalEntry {
    pub(super) request: Request,
    pub(super) disposition: Disposition,
    pub(super) request_started_us: Option<u64>,
    pub(super) received_at_us: Option<u64>,
    pub(super) period_end_us: Option<u64>,
}
impl TerminalEntry {
    pub(super) fn response(r: Response, disposition: Disposition) -> Self {
        let (start, received, end) = match r {
            Response::Reported(v) => (
                v.request_started_us,
                v.received_at_us,
                Some(v.period_end_us),
            ),
            Response::NotReported {
                request_started_us,
                received_at_us,
                ..
            } => (request_started_us, received_at_us, None),
        };
        Self {
            request: global_response_request(&r),
            disposition,
            request_started_us: Some(start),
            received_at_us: Some(received),
            period_end_us: end,
        }
    }
    pub(super) fn outcome(request: Request, outcome: Option<CustodyOutcome>) -> Self {
        match outcome {
            Some(CustodyOutcome::Refused(r, cause)) => {
                Self::response(r, Disposition::Refused(cause))
            }
            other => Self {
                request,
                disposition: match other {
                    Some(CustodyOutcome::Failed(_, cause)) => Disposition::Failed(cause),
                    _ => Disposition::Unknown,
                },
                request_started_us: None,
                received_at_us: None,
                period_end_us: None,
            },
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::observation_pipeline) struct RetirementSummary {
    pub(super) generation: u64,
    pub(super) known: usize,
    pub(super) unknown_incidents: u64,
    pub(super) classified: bool,
    pub(super) complete: bool,
    pub(super) shutdown_failed: bool,
    pub(super) expired_batches: u64,
}
pub(super) struct RetirementLedger {
    entries: Box<[Option<TerminalEntry>; RETIREMENT_CAPACITY]>,
    summary: RetirementSummary,
    len: usize,
}
impl RetirementLedger {
    pub(super) fn new() -> Self {
        Self {
            entries: Box::new([None; RETIREMENT_CAPACITY]),
            summary: RetirementSummary {
                classified: true,
                complete: true,
                ..Default::default()
            },
            len: 0,
        }
    }
    pub(super) fn begin(&mut self, generation: u64) -> bool {
        if !self.summary.classified || generation == 0 {
            return false;
        }
        let Some(expired) = self
            .summary
            .expired_batches
            .checked_add(u64::from(self.summary.generation > 0))
        else {
            return false;
        };
        self.entries.fill(None);
        self.len = 0;
        self.summary = RetirementSummary {
            generation,
            expired_batches: expired,
            ..Default::default()
        };
        true
    }
    pub(super) fn append(&mut self, entry: TerminalEntry) -> bool {
        if self.len == RETIREMENT_CAPACITY
            || entry.request.sampler_generation != self.summary.generation
            || self.entries[..self.len]
                .iter()
                .flatten()
                .any(|e| e.request == entry.request)
        {
            self.summary.unknown_incidents = self.summary.unknown_incidents.saturating_add(1);
            return false;
        }
        if entry.disposition == Disposition::Unknown {
            self.summary.unknown_incidents = self.summary.unknown_incidents.saturating_add(1);
        } else {
            self.summary.known += 1;
        }
        self.entries[self.len] = Some(entry);
        self.len += 1;
        true
    }
    pub(super) fn finish(&mut self, unknown: u64, shutdown_failed: bool) {
        self.summary.unknown_incidents = self.summary.unknown_incidents.max(unknown);
        self.summary.shutdown_failed = shutdown_failed;
        self.summary.classified = true;
        self.summary.complete = self.summary.unknown_incidents == 0 && !shutdown_failed;
    }
    pub(super) fn summary(&self) -> RetirementSummary {
        self.summary
    }
    #[cfg(test)]
    pub(super) fn entries(&self) -> impl Iterator<Item = &TerminalEntry> {
        self.entries.iter().flatten()
    }
}
