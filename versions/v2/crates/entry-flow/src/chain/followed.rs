//! The measurement beside the chain: each fusion proposal and the entry
//! its intention takes at the wall are followed for an hour, and the
//! first fusion side while flat is managed as one shadow position; a
//! pullback the support absorbed may open it too (`pullback`).
use super::EntryFlow;
use crate::record::{Book, Instant};
use crate::{Direction, FlowRecord, Origin};
use v2_execution_port::ExecutionPort;
use v2_runtime_core::UnixMicros;

impl<P: ExecutionPort> EntryFlow<P> {
    /// Follows the fusion proposal of `side`, opens its intention and
    /// hands it to the supervisor of the shadow position.
    pub(super) fn follow(
        &mut self,
        instant: &Instant,
        side: Direction,
        book: &Book<'_>,
    ) -> Option<FlowRecord> {
        self.followups.open(instant, side, book.mid);
        self.wall.intend(side, instant.at_us);
        let sigma = self.mids.sigma_bps(instant.at_us);
        let cause = crate::Cause {
            trigger: crate::OpenTrigger::Fusion,
            readings: crate::Readings::of(instant),
            ahead_rate: None,
        };
        self.supervisor
            .propose_because(side, instant.at_us, book.mid, sigma, Some(cause))
            .map(FlowRecord::Supervised)
    }

    /// Lets the open intentions read the push of `instant`, after a
    /// contradicted thesis opened its own; the shadow position reads it too.
    pub(super) fn watch_wall(&mut self, instant: &Instant, book: &Book<'_>) -> Vec<FlowRecord> {
        if let (None, Some(side)) = (instant.side, instant.thesis) {
            self.wall.intend_thesis(side, instant.at_us);
        }
        for entry in self.wall.observe(instant) {
            self.followups
                .open_from(instant, entry.entry, book.mid, Origin::Wall(entry));
        }
        let exposure = self.follow_conviction(instant, book);
        let closed = self.supervisor.observe(instant, book.mid);
        let mut opened = None;
        if let Some(entry) = self.pullback.observe(instant) {
            self.followups
                .open_from(instant, entry.entry, book.mid, Origin::Wall(entry));
            if self.supervisor.from_pullback() {
                let sigma = self.mids.sigma_bps(instant.at_us);
                let cause = crate::Cause {
                    trigger: crate::OpenTrigger::Pullback,
                    readings: crate::Readings::of(instant),
                    ahead_rate: Some(self.pullback.last_ahead()),
                };
                opened = self.supervisor.propose_because(
                    entry.entry,
                    instant.at_us,
                    book.mid,
                    sigma,
                    Some(cause),
                );
            }
        }
        closed
            .into_iter()
            .chain(opened)
            .map(FlowRecord::Supervised)
            .chain(exposure)
            .collect()
    }

    /// Hands the conviction of the next instant and the risk role's net
    /// to the exposure (`entry-flow::conviction`, read by the owner).
    pub fn set_conviction(&mut self, reading: Option<crate::ConvictionReading>, risk: Option<f64>) {
        self.conviction = reading.map(|reading| (reading, risk));
    }

    /// The activity's day, for the day memory.
    #[must_use]
    pub fn activity_day(&self) -> crate::Samples {
        self.activity.day()
    }

    /// Resumes the activity's day a previous process kept.
    pub fn resume_activity(&mut self, sigma: crate::Samples) {
        self.activity.resume(sigma);
    }

    /// How much the price moves now (`entry-flow::activity`).
    #[must_use]
    pub const fn activity(&self) -> Option<crate::ActivityReading> {
        self.activity_reading
    }

    /// Lets the exposure follow the conviction of `instant`.
    fn follow_conviction(&mut self, instant: &Instant, book: &Book<'_>) -> Option<FlowRecord> {
        let keys = &self.settings;
        let round_trip_bps = 2.0 * keys.execution.taker_fee_bps;
        let sigma = self.mids.sigma_bps(instant.at_us);
        self.activity_reading =
            self.activity
                .observe(instant.at_us, book.mid, sigma, round_trip_bps);
        let room = keys.direction.exposure.room_cost_multiple;
        let (reading, role_net) = self.conviction.take()?;
        let risk = crate::RiskGate {
            role_net,
            market_blocked: book.age_us > self.policy.stale_after_us
                || book.spread_bps > self.policy.max_spread_bps,
            no_room: self.activity_reading.is_none_or(|a| a.room < room),
        };
        self.exposure
            .observe(instant.at_us, book.mid, &reading, risk)
            .map(|change| {
                let activity = self.activity_reading;
                FlowRecord::Exposure(Box::new(crate::ExposureChange { activity, ..change }))
            })
    }

    /// Seeds the volatility window with the midpoints a warm start
    /// resumed, oldest first, so the barriers need not wait their span.
    pub fn seed_mids(&mut self, mids: impl IntoIterator<Item = (UnixMicros, f64)>) {
        for (at_us, mid) in mids {
            self.mids.push(at_us, mid);
        }
    }
}
