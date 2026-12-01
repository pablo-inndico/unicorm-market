//! Fixed short-campaign correlation; callbacks never wait for other callbacks.
use super::super::body_owner::Identity;
use super::*;
use std::sync::Arc;
use v2_market_observation::{DataClass, ObservationFamily, SourceRoute};
use v2_runtime_core::SharedSettingsSnapshot;
pub(crate) struct State {
    pub settings: SharedSettingsSnapshot,
    pub(super) flows: [Option<Flow>; FLOW_CAPACITY],
    pub(super) events: u64,
    pub(super) first_fault: Option<FlowFault>,
    pub(super) observed_age_max: Option<(Key, Age)>,
}
impl State {
    pub(crate) fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            settings,
            flows: [None; FLOW_CAPACITY],
            events: 0,
            first_fault: None,
            observed_age_max: None,
        }
    }
    pub(crate) fn record(
        &mut self,
        settings: &SharedSettingsSnapshot,
        event: Event,
    ) -> Result<(), FlowFault> {
        let result = (|| {
            if !Arc::ptr_eq(&self.settings, settings) {
                return Err(FlowFault::Settings);
            }
            let key = match event {
                Event::Send { key, .. } | Event::Pop { key, .. } | Event::Age { key, .. } => key,
            };
            classify(key, &self.settings)?;
            let next = self.events.checked_add(1).ok_or(FlowFault::Overflow)?;
            let index = self
                .flows
                .iter()
                .position(|f| f.is_some_and(|f| f.key == key))
                .or_else(|| self.flows.iter().position(Option::is_none))
                .ok_or(FlowFault::Capacity)?;
            self.events = next;
            if let Event::Age { value, .. } = event {
                if self
                    .observed_age_max
                    .is_none_or(|(_, a)| value.literal_us > a.literal_us)
                {
                    self.observed_age_max = Some((key, value));
                }
            }
            let flow = self.flows[index].get_or_insert_with(|| Flow::new(key));
            let updated = flow.apply(event);
            if let Err(fault) = updated {
                flow.fault.get_or_insert(fault);
            }
            updated
        })();
        if let Err(fault) = result {
            self.first_fault.get_or_insert(fault);
        }
        result
    }
    pub(crate) fn matched(&self, key: Key) -> Option<Record> {
        self.flows.iter().flatten().find(|f| f.key == key)?.joined()
    }
    pub(crate) fn view(&self) -> Summary {
        let mut s = Summary {
            events: self.events,
            first_fault: self.first_fault,
            observed_age_max: self.observed_age_max,
            full_attempts: Some(0),
            ..Summary::default()
        };
        for f in self.flows.iter().flatten() {
            s.occupied += 1;
            s.full_attempts = s.full_attempts.and_then(|n| n.checked_add(f.full_attempts));
            if f.fault.is_some() {
                s.faulted += 1;
                continue;
            }
            let Some(r) = f.joined() else {
                if f.accepted.is_none()
                    && f.pop.is_none()
                    && f.age.is_none()
                    && matches!(
                        f.last_outcome,
                        Some(SendOutcome::Disconnected | SendOutcome::Unavailable)
                    )
                {
                    s.rejected += 1;
                } else {
                    s.pending += 1;
                }
                continue;
            };
            let kind = usize::from(matches!(f.key.identity, Identity::Quality { .. }));
            s.matched += 1;
            s.by_kind[kind] += 1;
            s.cpu_complete += usize::from(!r.bounds.missing_cpu && !r.bounds.missing_thread);
            for rank in 0..4 {
                if s.worst[kind][rank].is_none_or(|old| score(r, rank) > score(old, rank)) {
                    s.worst[kind][rank] = Some(r);
                }
            }
        }
        if s.full_attempts.is_none() {
            s.first_fault.get_or_insert(FlowFault::Overflow);
        }
        s
    }
}
impl Flow {
    fn new(key: Key) -> Self {
        Self {
            key,
            accepted: None,
            last_attempt: None,
            last_full: None,
            full_attempts: 0,
            last_outcome: None,
            pop: None,
            age: None,
            bounds: None,
            fault: None,
        }
    }
    fn apply(&mut self, event: Event) -> Result<(), FlowFault> {
        if let Some(f) = self.fault {
            return Err(f);
        }
        match event {
            Event::Send {
                attempt, outcome, ..
            } => {
                if attempt.serial == 0
                    || self.accepted.is_some()
                    || self
                        .last_attempt
                        .is_some_and(|p| attempt.serial <= p.serial)
                {
                    return Err(FlowFault::Duplicate);
                }
                if self.key.constructed.domain != ClockDomain::MapperMonotonic
                    || attempt.span.before.stamp.domain != ClockDomain::MapperMonotonic
                    || attempt.span.after.stamp.domain != ClockDomain::MapperMonotonic
                {
                    return Err(FlowFault::Geometry(Fault::ClockDomain));
                }
                if attempt.span.before.stamp.at_us < self.key.constructed.at_us
                    || attempt.span.after.stamp.at_us < attempt.span.before.stamp.at_us
                    || self
                        .last_attempt
                        .is_some_and(|p| attempt.span.before.stamp.at_us < p.span.after.stamp.at_us)
                {
                    return Err(FlowFault::Geometry(Fault::ClockOrder));
                }
                self.last_attempt = Some(attempt);
                self.last_outcome = Some(outcome);
                match outcome {
                    SendOutcome::Accepted => self.accepted = Some(attempt),
                    SendOutcome::Full => {
                        self.full_attempts = self
                            .full_attempts
                            .checked_add(1)
                            .ok_or(FlowFault::Overflow)?;
                        self.last_full = Some(attempt);
                    }
                    SendOutcome::Disconnected | SendOutcome::Unavailable => {}
                }
            }
            Event::Pop { span, .. } => {
                if self.pop.is_some() {
                    return Err(FlowFault::Duplicate);
                }
                self.pop = Some(span);
            }
            Event::Age { value, owner, .. } => {
                if self.age.is_some() {
                    return Err(FlowFault::Duplicate);
                }
                if owner.marks.iter().flatten().any(|m| {
                    m.point.stamp.domain != ClockDomain::MapperMonotonic
                        || m.point.stamp.at_us > value.observed.stamp.at_us
                        || matches!((m.point.thread,value.observed.thread),(Some(a),Some(b))if a!=b)
                }) {
                    return Err(FlowFault::OwnerWindow);
                }
                self.age = Some((value, owner));
            }
        }
        match derive(Times {
            constructed: self.key.constructed,
            send: self.accepted.map(|a| a.span),
            pop: self.pop,
            age: self.age.map(|a| a.0),
        }) {
            Ok(bounds) => self.bounds = Some(bounds),
            Err(Fault::Incomplete) => {}
            Err(fault) => return Err(FlowFault::Geometry(fault)),
        }
        Ok(())
    }
    fn joined(&self) -> Option<Record> {
        if self.fault.is_some() {
            return None;
        }
        let (age, owner) = self.age?;
        Some(Record {
            key: self.key,
            accepted: self.accepted?,
            pop: self.pop?,
            age,
            owner,
            full_attempts: self.full_attempts,
            bounds: self.bounds?,
        })
    }
}
fn classify(key: Key, settings: &SharedSettingsSnapshot) -> Result<usize, FlowFault> {
    let source = key.header.sample.source;
    if key.header.family != ObservationFamily::TopTraderPositionRatio
        || source.route != SourceRoute::TopTraderPositionRatio
        || source.source_generation == 0
        || source.settings_revision != settings.revision()
        || source.settings_fingerprint != settings.fingerprint()
        || source.pair.as_str() != settings.pair().as_str()
    {
        return Err(FlowFault::Identity);
    }
    match (key.identity, key.header.data_class) {
        (
            Identity::Reported {
                request,
                period_end_us,
            },
            DataClass::ProviderAggregateSample,
        ) if request > 0 && period_end_us == key.header.sample.event_time_us => Ok(0),
        (Identity::Quality { assessment, .. }, DataClass::QualityMetadata) if assessment > 0 => {
            Ok(1)
        }
        _ => Err(FlowFault::Identity),
    }
}
fn score(r: Record, rank: usize) -> u64 {
    match rank {
        0 => r.age.literal_us,
        1 => r.bounds.producer_held.upper_us,
        2 => r.bounds.receiver_wait.upper_us,
        _ => r.bounds.post_pop.upper_us,
    }
}
