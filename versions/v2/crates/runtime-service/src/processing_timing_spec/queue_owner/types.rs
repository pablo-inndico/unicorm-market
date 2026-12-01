//! Canonical microseconds and immutable observed brackets, never exact commits.
use std::thread::ThreadId;
pub(crate) const FLOW_CAPACITY: usize = 256;
pub(crate) const OWNER_WINDOW: usize = 16;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ClockDomain {
    MapperMonotonic,
    Foreign,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Stamp {
    pub at_us: u64,
    pub domain: ClockDomain,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Point {
    pub stamp: Stamp,
    pub cpu_us: Option<u64>,
    pub thread: Option<ThreadId>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Bracket {
    pub before: Point,
    pub after: Point,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Age {
    pub observed: Point,
    pub literal_us: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Times {
    pub constructed: Stamp,
    pub send: Option<Bracket>,
    pub pop: Option<Bracket>,
    pub age: Option<Age>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Range {
    pub lower_us: u64,
    pub upper_us: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Bounds {
    pub producer_held: Range,
    pub receiver_wait: Range,
    pub post_pop: Range,
    pub send_cpu_us: Option<u64>,
    pub pop_cpu_us: Option<u64>,
    pub post_pop_cpu_us: Option<u64>,
    pub missing_cpu: bool,
    pub missing_thread: bool,
    pub quantized_clock_only: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Fault {
    Incomplete,
    ClockDomain,
    ClockOrder,
    LiteralAge,
    Thread,
    CpuOrder,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Key {
    pub header: v2_market_observation::ObservationHeader,
    pub identity: super::super::body_owner::Identity,
    pub constructed: Stamp,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SendOutcome {
    Accepted,
    Full,
    Disconnected,
    Unavailable,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Attempt {
    pub serial: u64,
    pub span: Bracket,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Activity {
    LoopStart,
    OrdinaryPopped,
    BeforeOrdinary,
    AfterOrdinary,
    AuditPopped,
    BeforeAudit,
    AfterAudit,
    BeforeTimer,
    AfterTimer,
    BeforeLoss,
    AfterLoss,
    BeforeChildJoin,
    AfterChildJoin,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct OwnerMark {
    pub activity: Activity,
    pub point: Point,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct OwnerHistory {
    pub total: u64,
    pub marks: [Option<OwnerMark>; OWNER_WINDOW],
}
// Keep fixed owner history inline: callbacks copy events without heap allocation.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Event {
    Send {
        key: Key,
        attempt: Attempt,
        outcome: SendOutcome,
    },
    Pop {
        key: Key,
        span: Bracket,
    },
    Age {
        key: Key,
        value: Age,
        owner: OwnerHistory,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FlowFault {
    Settings,
    Identity,
    Duplicate,
    Overflow,
    Capacity,
    OwnerWindow,
    Geometry(Fault),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Record {
    pub key: Key,
    pub accepted: Attempt,
    pub pop: Bracket,
    pub age: Age,
    pub owner: OwnerHistory,
    pub full_attempts: u64,
    pub bounds: Bounds,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Flow {
    pub key: Key,
    pub accepted: Option<Attempt>,
    pub last_attempt: Option<Attempt>,
    pub last_full: Option<Attempt>,
    pub full_attempts: u64,
    pub last_outcome: Option<SendOutcome>,
    pub pop: Option<Bracket>,
    pub age: Option<(Age, OwnerHistory)>,
    pub bounds: Option<Bounds>,
    pub fault: Option<FlowFault>,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Summary {
    pub events: u64,
    pub occupied: usize,
    pub matched: usize,
    pub cpu_complete: usize,
    pub pending: usize,
    pub rejected: usize,
    pub faulted: usize,
    pub full_attempts: Option<u64>,
    pub first_fault: Option<FlowFault>,
    pub observed_age_max: Option<(Key, Age)>,
    pub by_kind: [usize; 2],
    pub worst: [[Option<Record>; 4]; 2],
}
