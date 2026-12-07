use super::*;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
#[derive(Clone, Debug)]
pub struct AdaptiveRow {
    pub temporal: EvaluationRow,
    pub features: [FeatureScalar; 6],
    pub provenance: [Option<StudySourceStamp>; 3],
    pub scopes: [Option<NativeMetricScope>; 6],
}
pub struct AdaptiveRows {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) rows: VecDeque<AdaptiveRow>,
    pub(super) clock: Option<UnixMicros>,
    last: Option<EvaluationReference>,
    route: Option<[u8; 32]>,
    last_origin: Option<UnixMicros>,
    reference_floor: UnixMicros,
    pub evicted: usize,
    pub rejected: usize,
}
impl AdaptiveRows {
    pub fn new(settings: SharedSettingsSnapshot) -> Result<Self, InputReason> {
        if !settings.candidate().adaptive_model.enabled {
            return Err(InputReason::NotAdmitted);
        }
        if settings.candidate().adaptive_model.retention_us
            <= settings.candidate().operation_horizon_us
        {
            return Err(InputReason::OutOfRange);
        }
        let mut rows = VecDeque::new();
        rows.try_reserve_exact(ADAPTIVE_MAX_ROWS)
            .map_err(|_| InputReason::Capacity)?;
        let s = Self {
            settings,
            rows,
            clock: None,
            last: None,
            route: None,
            last_origin: None,
            reference_floor: 0,
            evicted: 0,
            rejected: 0,
        };
        if s.requested_bytes().is_none_or(|x| x > ADAPTIVE_TOTAL_BYTES) {
            return Err(InputReason::Capacity);
        }
        Ok(s)
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn rows(&self) -> &VecDeque<AdaptiveRow> {
        &self.rows
    }
    pub fn requested_bytes(&self) -> Option<usize> {
        self.settings.requested_allocation_bytes()?.checked_add(
            self.rows.capacity() * std::mem::size_of::<AdaptiveRow>()
                + std::mem::size_of::<Self>()
                + MODEL_RESERVE_BYTES
                + 4 * 1024 * 1024,
        )
    }
    fn finalize(&mut self, now: UnixMicros, inclusive: bool) {
        let cadence = self.settings.operation_profile().policy.decision_cadence_us;
        for r in &mut self.rows {
            let t = &mut r.temporal;
            if t.state == EvaluationLabelState::Pending
                && (now > t.deadline_us || inclusive && now == t.deadline_us)
            {
                t.state = match crate::forward_evaluation::outcome(t, cadence) {
                    Ok(y) => EvaluationLabelState::Matured(y),
                    Err(e) => EvaluationLabelState::Excluded(e),
                };
            }
        }
    }
    pub fn advance(&mut self, now: UnixMicros) -> Result<(), InputReason> {
        if self.clock.is_some_and(|old| now < old) {
            return Err(InputReason::OutOfOrder);
        }
        self.clock = Some(now);
        self.finalize(now, true);
        self.expire(now);
        Ok(())
    }
    fn expire(&mut self, now: UnixMicros) {
        let cutoff = now.saturating_sub(self.settings.candidate().adaptive_model.retention_us);
        while self
            .rows
            .front()
            .is_some_and(|r| r.temporal.origin_us < cutoff)
        {
            self.rows.pop_front();
            self.evicted += 1;
        }
    }
    /// A temporary reference outage erases candidates, never restores expired outcomes.
    pub fn suspend_reference(&mut self, now: UnixMicros) -> Result<(), InputReason> {
        if self.clock.is_some_and(|p| now < p) {
            return Err(InputReason::OutOfOrder);
        }
        self.clock = Some(now);
        self.reference_floor = self.reference_floor.max(now);
        for row in &mut self.rows {
            if row.temporal.state == EvaluationLabelState::Pending {
                row.temporal.endpoint = None;
            }
        }
        self.finalize(now, true);
        self.expire(now);
        Ok(())
    }
    pub fn invalidate(&mut self, now: UnixMicros, reason: InputReason) -> Result<(), InputReason> {
        if self.clock.is_some_and(|old| now < old) {
            return Err(InputReason::OutOfOrder);
        }
        self.clock = Some(now);
        for r in &mut self.rows {
            if r.temporal.state == EvaluationLabelState::Pending {
                r.temporal.state =
                    EvaluationLabelState::Excluded(EvaluationExclusion::InvalidSource(reason));
            }
        }
        self.last = None;
        self.route = None;
        self.rejected += 1;
        self.expire(now);
        Ok(())
    }
    pub fn observe(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<(), InputReason> {
        let now = c.as_of_us;
        if self.clock.is_some_and(|old| now < old) {
            return Err(InputReason::OutOfOrder);
        }
        if !Arc::ptr_eq(&self.settings, &c.settings)
            || !Arc::ptr_eq(&self.settings, &input.settings)
        {
            self.invalidate(now, InputReason::ForeignSettings)?;
            return Err(InputReason::ForeignSettings);
        }
        self.clock = Some(now);
        if input
            .requested_owned_bytes()
            .is_none_or(|bytes| bytes > 2 * 1024 * 1024)
        {
            self.invalidate(now, InputReason::Capacity)?;
            return Err(InputReason::Capacity);
        }
        let selected = match admit_analysis_inputs(input, c) {
            Ok(s) => s,
            Err(e) => {
                self.invalidate(now, e)?;
                return Err(e);
            }
        };
        if let Err(e) = select_baseline_features(
            selected.clone(),
            &FeatureSchema::for_model(BaselineModel::B0),
            c,
        ) {
            self.invalidate(now, e)?;
            return Err(e);
        }
        let source = selected
            .input
            .context
            .as_ref()
            .and_then(|p| p.source.as_ref())
            .ok_or(InputReason::MissingProvenance)?;
        if !c.sources.iter().any(|w| w == &source.current) {
            self.invalidate(now, InputReason::OutOfOrder)?;
            return Err(InputReason::OutOfOrder);
        }
        let p = EvaluationReference {
            midpoint: selected.midpoint.ok_or(InputReason::InvalidBook)?,
            generation: source.current.generation,
            sequence: source.current.sequence,
            publication_revision: source.publication_revision,
            event_at_us: source.event_at_us,
            received_at_us: source.received_at_us,
            calculated_at_us: source.calculated_at_us,
            published_at_us: source.published_at_us,
            observed_at_us: now,
        };
        if p.received_at_us <= self.reference_floor {
            self.invalidate(now, InputReason::Stale)?;
            return Err(InputReason::Stale);
        }
        let route: [u8; 32] = Sha256::digest(source.current.route.as_bytes()).into();
        if let Some(old) = self.last {
            if old.generation != p.generation || self.route != Some(route) {
                self.invalidate(now, InputReason::GenerationChanged)?;
            } else if p.sequence < old.sequence
                || p.publication_revision < old.publication_revision
                || p.received_at_us < old.received_at_us
                || p.published_at_us < old.published_at_us
                || p.calculated_at_us < old.calculated_at_us
                || p.sequence == old.sequence
                    && (p.midpoint != old.midpoint
                        || p.received_at_us != old.received_at_us
                        || p.event_at_us != old.event_at_us)
                || p.publication_revision == old.publication_revision
                    && (EvaluationReference {
                        observed_at_us: old.observed_at_us,
                        ..p
                    }) != old
            {
                self.invalidate(now, InputReason::OutOfOrder)?;
                return Err(InputReason::OutOfOrder);
            }
        }
        self.finalize(now, false);
        for r in &mut self.rows {
            if r.temporal.state == EvaluationLabelState::Pending && now <= r.temporal.deadline_us {
                r.temporal.endpoint = Some(p);
            }
        }
        self.last = Some(p);
        self.route = Some(route);
        self.finalize(now, true);
        self.expire(now);
        if self.last_origin.is_some_and(|at| {
            now - at < self.settings.operation_profile().policy.decision_cadence_us
        }) {
            return Ok(());
        }
        let vector = match select_baseline_features(
            selected.clone(),
            &FeatureSchema::for_model(BaselineModel::C1),
            c,
        ) {
            Ok(v) => v,
            Err(_) => {
                self.rejected += 1;
                return Ok(());
            }
        };
        if selected.metrics[4..].iter().any(|m| {
            m.source
                .as_ref()
                .is_none_or(|s| !c.sources.iter().any(|w| w == &s.current))
        }) {
            self.rejected += 1;
            return Err(InputReason::OutOfOrder);
        }
        if self.rows.len() == ADAPTIVE_MAX_ROWS {
            self.rows.pop_front();
            self.evicted += 1;
        }
        let provenance = std::array::from_fn(|k| {
            let s = if k == 0 {
                Some(source)
            } else {
                selected.metrics[if k == 1 { 4 } else { 5 }].source.as_ref()
            }?;
            Some(StudySourceStamp {
                route_sha256: Sha256::digest(s.current.route.as_bytes()).into(),
                generation: s.current.generation,
                sequence: s.current.sequence,
                publication_revision: s.publication_revision,
                event_at_us: s.event_at_us,
                received_at_us: s.received_at_us,
                calculated_at_us: s.calculated_at_us,
                published_at_us: s.published_at_us,
            })
        });
        self.rows.push_back(AdaptiveRow {
            temporal: EvaluationRow {
                phase: EvaluationPhase::Fit,
                origin_us: now,
                deadline_us: now
                    .checked_add(self.settings.candidate().operation_horizon_us)
                    .ok_or(InputReason::OutOfRange)?,
                origin: p,
                forecast: None,
                endpoint: Some(p),
                state: EvaluationLabelState::Pending,
            },
            features: vector
                .values
                .try_into()
                .map_err(|_| InputReason::WrongDefinition)?,
            provenance,
            scopes: std::array::from_fn(|i| selected.metrics[i].scope),
        });
        self.last_origin = Some(now);
        Ok(())
    }
}
