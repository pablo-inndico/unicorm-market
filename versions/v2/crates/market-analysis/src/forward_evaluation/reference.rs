use super::*;
impl ForwardEvaluator {
    /// Read an actual native publication NOW; embedded old clocks cannot backfill observation.
    /// A rejected observation advances time/censors pending rows, never completed ones.
    pub fn observe(
        &mut self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<(), EvaluationError> {
        self.set_clock(c.as_of_us)?;
        let result = self.read_reference(input, c);
        let (point, route) = match result {
            Ok(p) => p,
            Err(r) => {
                self.censor(r);
                return Err(r.into());
            }
        };
        let failure = if self.route.as_ref().is_some_and(|r| r != &route) {
            Some(InputReason::WrongSource)
        } else {
            self.last.and_then(|old| {
                if point.generation != old.generation {
                    Some(InputReason::GenerationChanged)
                } else if point.sequence < old.sequence
                    || point.publication_revision < old.publication_revision
                    || point.received_at_us < old.received_at_us
                    || point.published_at_us < old.published_at_us
                {
                    Some(InputReason::OutOfOrder)
                } else if (point.sequence == old.sequence
                    && (point.midpoint != old.midpoint
                        || point.event_at_us != old.event_at_us
                        || point.received_at_us != old.received_at_us))
                    || (point.publication_revision == old.publication_revision
                        && (EvaluationReference {
                            observed_at_us: old.observed_at_us,
                            ..point
                        }) != old)
                {
                    Some(InputReason::MissingProvenance)
                } else {
                    None
                }
            })
        };
        if let Some(r) = failure {
            self.censor(r);
            return Err(r.into());
        }
        if point.received_at_us <= self.reference_floor {
            self.censor(InputReason::Stale);
            return Err(InputReason::Stale.into());
        }
        self.finalize(c.as_of_us, false);
        if self.route.is_none() {
            self.route = Some(route);
        }
        for row in &mut self.rows {
            if row.state != EvaluationLabelState::Pending {
                continue;
            }
            if row.origin.generation != point.generation {
                row.state = EvaluationLabelState::Excluded(EvaluationExclusion::InvalidSource(
                    InputReason::GenerationChanged,
                ));
            } else if point.observed_at_us <= row.deadline_us.saturating_add(self.endpoint_grace_us)
            {
                row.endpoint = Some(point);
            }
        }
        self.last = Some(point);
        self.finalize(c.as_of_us, true);
        Ok(())
    }
    pub(super) fn read_reference(
        &self,
        input: Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<(EvaluationReference, String), InputReason> {
        if !Arc::ptr_eq(self.settings(), &c.settings)
            || !Arc::ptr_eq(self.settings(), &input.settings)
        {
            return Err(InputReason::ForeignSettings);
        }
        if c.sources.len() > 3 {
            return Err(InputReason::Capacity);
        }
        let mut peak = input
            .requested_owned_bytes()
            .ok_or(InputReason::Capacity)?
            .saturating_add(RESERVE)
            .saturating_add(c.sources.capacity() * std::mem::size_of::<SourceWatermark>());
        for s in &c.sources {
            peak = peak
                .saturating_add(s.route.capacity())
                .saturating_add(s.instrument.capacity());
        }
        self.check_budget(peak).map_err(|_| InputReason::Capacity)?;
        let selected = crate::admit_analysis_inputs(input, c)?;
        if selected.reference_reason != InputReason::None {
            return Err(selected.reference_reason);
        }
        let publication = selected
            .input
            .context
            .as_ref()
            .ok_or(InputReason::MissingInput)?;
        let source = publication
            .source
            .as_ref()
            .ok_or(InputReason::MissingProvenance)?;
        let current = c
            .sources
            .iter()
            .find(|s| s.owner == InputOwner::Context)
            .ok_or(InputReason::MissingProvenance)?;
        if source.current != *current {
            return Err(InputReason::OutOfOrder);
        }
        let point = EvaluationReference {
            midpoint: selected.midpoint.ok_or(InputReason::MissingInput)?,
            generation: source.current.generation,
            sequence: source.current.sequence,
            publication_revision: source.publication_revision,
            event_at_us: source.event_at_us,
            received_at_us: source.received_at_us,
            calculated_at_us: source.calculated_at_us,
            published_at_us: source.published_at_us,
            observed_at_us: c.as_of_us,
        };
        Ok((point, source.current.route.clone()))
    }
}
pub(crate) fn outcome(
    row: &EvaluationRow,
    cadence: u64,
) -> Result<EvaluationOutcome, EvaluationExclusion> {
    outcome_with_grace(row, cadence, 0)
}
/// `grace` lets the horizon reference be observed shortly after the deadline;
/// its age is then the distance from the deadline on either side.
pub(crate) fn outcome_with_grace(
    row: &EvaluationRow,
    cadence: u64,
    grace: u64,
) -> Result<EvaluationOutcome, EvaluationExclusion> {
    let p = row.endpoint.ok_or(EvaluationExclusion::MissingEndpoint)?;
    let closes = row.deadline_us.saturating_add(grace);
    if p.observed_at_us > closes || p.published_at_us > closes || p.received_at_us > closes {
        return Err(EvaluationExclusion::MissingEndpoint);
    }
    let age = row.deadline_us.abs_diff(p.received_at_us);
    if age > cadence {
        return Err(EvaluationExclusion::StaleEndpoint);
    }
    let y = 10000. * (p.midpoint / row.origin.midpoint - 1.);
    if !y.is_finite() {
        return Err(EvaluationExclusion::NonFinite);
    }
    let (scores, score_reason) = match row.forecast.map(|q| score_terminal_return(y, q)) {
        None => (None, None),
        Some(Ok(s)) => (Some(s), None),
        Some(Err(r)) => (None, Some(r)),
    };
    Ok(EvaluationOutcome {
        return_bps: y,
        endpoint_age_us: age,
        scores,
        score_reason,
    })
}
