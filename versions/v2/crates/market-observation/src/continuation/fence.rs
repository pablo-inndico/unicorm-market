use super::{ContinuationError, ContinuationInstanceId};

/// Value identity AFTER a complete parent turn. Construction alone is not
/// evidence of a completed transition, valid restore or committed storage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessingFence {
    instance: ContinuationInstanceId,
    ordinal: u64,
}
impl ProcessingFence {
    /// Constructs a value, not a verified completion capability.
    #[must_use]
    pub const fn new(instance: ContinuationInstanceId, completed_ordinal: u64) -> Self {
        Self {
            instance,
            ordinal: completed_ordinal,
        }
    }
    /// Exact parent instance; ordinals from different instances are unrelated.
    #[must_use]
    pub const fn instance(self) -> ContinuationInstanceId {
        self.instance
    }
    /// Completed-turn ordinal, with zero representing the initial boundary.
    #[must_use]
    pub const fn ordinal(self) -> u64 {
        self.ordinal
    }
}

/// Noncloneable completion capability from one begin call. Dropping it does
/// not complete its turn: the originating clock remains in flight.
///
/// ```compile_fail
/// use v2_market_observation::continuation::{ContinuationInstanceId, ProcessingClock};
/// let instance = ContinuationInstanceId::new(1, 1).unwrap();
/// let mut clock = ProcessingClock::new(instance);
/// let ticket = clock.begin().unwrap();
/// let duplicate = ticket.clone();
/// ```
#[derive(Debug)]
#[must_use = "complete the exact turn or invalidate its clock"]
pub struct ProcessingTicket {
    instance: ContinuationInstanceId,
    ordinal: u64,
}

/// Owned, nonblocking metadata clock, separate from domain arithmetic.
#[derive(Debug)]
pub struct ProcessingClock {
    completed: ProcessingFence,
    pending: bool,
    invalid: bool,
}

impl ProcessingClock {
    /// Starts one caller-owned instance at its initial metadata boundary.
    #[must_use]
    pub const fn new(instance: ContinuationInstanceId) -> Self {
        Self::from_fence(ProcessingFence::new(instance, 0))
    }
    /// Caller must verify seed/domain state separately. This merely resumes
    /// metadata and must not create concurrent clocks with the same instance.
    #[must_use]
    pub const fn from_fence(completed: ProcessingFence) -> Self {
        Self {
            completed,
            pending: false,
            invalid: false,
        }
    }
    /// Starts metadata for one complete turn; no domain callback is invoked.
    pub fn begin(&mut self) -> Result<ProcessingTicket, ContinuationError> {
        if self.invalid {
            return Err(ContinuationError::ClockInvalidated);
        }
        if self.pending {
            self.invalidate();
            return Err(ContinuationError::TransitionInFlight);
        }
        let Some(ordinal) = self.completed.ordinal.checked_add(1) else {
            self.invalidate();
            return Err(ContinuationError::OrdinalExhausted);
        };
        self.pending = true;
        Ok(ProcessingTicket {
            instance: self.completed.instance,
            ordinal,
        })
    }
    /// Consumes only the ticket for this clock's expected pending ordinal.
    pub fn complete(
        &mut self,
        ticket: ProcessingTicket,
    ) -> Result<ProcessingFence, ContinuationError> {
        if self.invalid {
            return Err(ContinuationError::ClockInvalidated);
        }
        if !self.pending
            || ticket.instance != self.completed.instance
            || self.completed.ordinal.checked_add(1) != Some(ticket.ordinal)
        {
            self.invalidate();
            return Err(ContinuationError::UnexpectedTicket);
        }
        self.completed = ProcessingFence::new(self.completed.instance, ticket.ordinal);
        self.pending = false;
        Ok(self.completed)
    }
    /// Refuses export during partial transitions or after metadata failure.
    pub fn current_fence(&self) -> Result<ProcessingFence, ContinuationError> {
        if self.invalid {
            Err(ContinuationError::ClockInvalidated)
        } else if self.pending {
            Err(ContinuationError::TransitionInFlight)
        } else {
            Ok(self.completed)
        }
    }
    /// Irreversible for this clock. A new instance is a separate ownership act.
    pub fn invalidate(&mut self) {
        self.invalid = true;
    }
}
