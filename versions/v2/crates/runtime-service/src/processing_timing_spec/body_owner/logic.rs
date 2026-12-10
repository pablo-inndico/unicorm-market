//! Pure bounded correlation; numerical market state is never read or mutated.
use super::*;
use v2_market_observation::{
    DataClass as D, ObservationFamily as F, ObservationPayload as P, TypedObservation,
    continuation::ProcessingFence,
};
pub(super) struct State {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) data: Summary,
    last_parent: Option<ProcessingFence>,
}
fn bump(value: &mut u64, flags: &mut u32) {
    if let Some(next) = value.checked_add(1) {
        *value = next;
    } else {
        *flags |= OVERFLOW;
    }
}
fn identity(v: TypedObservation) -> Option<Identity> {
    match (v.header.family, v.header.data_class, v.payload) {
        (
            F::TopTraderPositionRatio,
            D::ProviderAggregateSample,
            P::TopTraderPositionRatioDetails(d),
        ) if d.request_sequence > 0 => Some(Identity::Reported {
            request: d.request_sequence,
            period_end_us: d.period_end_us,
        }),
        (F::TopTraderPositionRatio, D::QualityMetadata, P::TopTraderPositionQuality(q))
            if q.assessment_sequence > 0 =>
        {
            Some(Identity::Quality {
                assessment: q.assessment_sequence,
                kind: q.kind,
                request: q.request_sequence,
            })
        }
        (F::ExecutedTrade, D::DirectMarketEvent, P::ExecutedTrade { .. }) => {
            Some(Identity::Trade {
                native_sequence: (v.header.sample.provider_sequence > 0)
                    .then_some(v.header.sample.provider_sequence),
            })
        }
        _ => None,
    }
}
fn matching(
    sample: &Sample,
    probe: actual_owner::Probe,
    fence: Option<ProcessingFence>,
) -> Option<u64> {
    let scope = sample.scope?;
    let fence = fence?;
    let last = probe.last?;
    if !probe.available
        || probe.flags != 0
        || probe.current.is_some()
        || probe.instance != Some(scope.instance)
        || fence.instance() != scope.instance
        || last.progress.token != scope.token
        || !matches!(last.progress.unit, actual_owner::Unit::Ordinary)
        || last.progress.source != Some(scope.source)
        || last.progress.before_ordinal != scope.before_ordinal
        || last.completed_ordinal != Some(fence.ordinal())
        || scope.before_ordinal.checked_add(1) != Some(fence.ordinal())
    {
        return None;
    }
    Some(fence.ordinal())
}
impl State {
    pub(super) fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            data: Summary {
                settings_identity: (settings.revision(), settings.fingerprint()),
                ..Default::default()
            },
            settings,
            last_parent: None,
        }
    }
    pub(super) fn begin(
        &mut self,
        settings: &SharedSettingsSnapshot,
        value: TypedObservation,
        probe: actual_owner::Probe,
        queue_us: u64,
        at: Point,
    ) -> Option<u64> {
        if !Arc::ptr_eq(settings, &self.settings)
            || (
                value.header.sample.source.settings_revision,
                value.header.sample.source.settings_fingerprint,
            ) != self.data.settings_identity
        {
            self.data.flags |= BAD_SETTINGS;
            return None;
        }
        let Some(identity) = identity(value) else {
            bump(&mut self.data.skipped, &mut self.data.flags);
            return None;
        };
        let Some(serial) = self.data.started.checked_add(1) else {
            self.data.flags |= OVERFLOW;
            return None;
        };
        if let Some(stale) = self.data.pending.take() {
            self.incomplete(stale);
        }
        let source = (value.header.family, value.header.sample.provider_sequence);
        let scope = (probe.flags == 0)
            .then(|| Scope::read(probe, source))
            .flatten();
        if scope.is_none() {
            self.data.flags |= BAD_SCOPE;
        }
        if at.cpu_us.is_none() {
            self.data.flags |= MISSING_CPU;
        }
        self.data.started = serial;
        bump(
            &mut self.data.observed[identity.index()],
            &mut self.data.flags,
        );
        self.data.pending = Some(Sample {
            witness_serial: serial,
            identity,
            header: value.header,
            scope,
            queue_us,
            begin: at,
            phases: [None; 5],
            end: None,
            body_wall_us: None,
            enclosing_wall_us: None,
            enclosing_cpu_us: None,
            completed_ordinal: None,
            interrupted: false,
        });
        Some(serial)
    }
    pub(super) fn mark(&mut self, serial: u64, phase: Phase, at: Point) {
        if let Some(p) = self
            .data
            .pending
            .as_mut()
            .filter(|p| p.witness_serial == serial)
        {
            let previous = p.phases.iter().flatten().last().copied().unwrap_or(p.begin);
            if at.at_us < previous.at_us
                || at.cpu_us.zip(previous.cpu_us).is_some_and(|(a, b)| a < b)
            {
                self.data.flags |= CLOCK;
            }
            if at.cpu_us.is_none() {
                self.data.flags |= MISSING_CPU;
            }
            p.phases[phase as usize] = Some(at);
        }
    }
    pub(super) fn end(&mut self, serial: u64, wall_us: u64, at: Point) {
        if let Some(p) = self
            .data
            .pending
            .as_mut()
            .filter(|p| p.witness_serial == serial)
        {
            if p.end.is_some() {
                self.data.flags |= INCOMPLETE;
                return;
            }
            let previous = p.phases.iter().flatten().last().copied().unwrap_or(p.begin);
            if at.at_us < previous.at_us
                || at.cpu_us.zip(previous.cpu_us).is_some_and(|(a, b)| a < b)
            {
                self.data.flags |= CLOCK;
            }
            p.end = Some(at);
            p.body_wall_us = Some(wall_us);
            p.enclosing_wall_us = at.at_us.checked_sub(p.begin.at_us);
            p.enclosing_cpu_us = p
                .begin
                .cpu_us
                .zip(at.cpu_us)
                .and_then(|(a, b)| b.checked_sub(a));
            if p.enclosing_wall_us.is_none() {
                self.data.flags |= CLOCK;
            }
            if p.enclosing_cpu_us.is_none() {
                self.data.flags |= MISSING_CPU;
            }
            bump(&mut self.data.ended, &mut self.data.flags);
        }
    }
    pub(super) fn interrupt(&mut self, serial: u64) {
        if let Some(p) =
            self.data.pending.as_mut().filter(|p| {
                p.witness_serial == serial && p.body_wall_us.is_none() && !p.interrupted
            })
        {
            p.interrupted = true;
            self.data.flags |= INCOMPLETE;
            bump(&mut self.data.interrupted, &mut self.data.flags);
        }
    }
    fn incomplete(&mut self, sample: Sample) {
        self.data.flags |= INCOMPLETE;
        bump(
            &mut self.data.incomplete_by_kind[sample.identity.index()],
            &mut self.data.flags,
        );
        self.data.last_incomplete = Some(sample);
    }
    pub(super) fn complete(&mut self, probe: actual_owner::Probe, fence: Option<ProcessingFence>) {
        let Some(mut sample) = self.data.pending.take() else {
            return;
        };
        let ordinal = matching(&sample, probe, fence).filter(|&ordinal| {
            self.last_parent.is_none_or(|last| {
                Some(last.instance()) == probe.instance && last.ordinal() < ordinal
            })
        });
        let Some(ordinal) = ordinal else {
            self.data.flags |= BAD_SCOPE;
            self.incomplete(sample);
            return;
        };
        sample.completed_ordinal = Some(ordinal);
        self.last_parent = fence;
        bump(&mut self.data.parent_completed, &mut self.data.flags);
        if sample.body_wall_us.is_none() || sample.interrupted {
            self.incomplete(sample);
            return;
        }
        let index = sample.identity.index();
        bump(&mut self.data.completed, &mut self.data.flags);
        bump(&mut self.data.complete_by_kind[index], &mut self.data.flags);
        if self.data.worst_wall[index].is_none_or(|old| old.body_wall_us < sample.body_wall_us) {
            self.data.worst_wall[index] = Some(sample);
        }
        if sample.enclosing_cpu_us.is_some()
            && self.data.worst_cpu[index]
                .is_none_or(|old| old.enclosing_cpu_us < sample.enclosing_cpu_us)
        {
            self.data.worst_cpu[index] = Some(sample);
        }
        if self.data.worst_queue[index].is_none_or(|old| old.queue_us < sample.queue_us) {
            self.data.worst_queue[index] = Some(sample);
        }
    }
}
