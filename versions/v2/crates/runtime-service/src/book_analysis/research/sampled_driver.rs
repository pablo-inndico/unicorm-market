//! Optional research consumer reusing the accepted native port and reference cursor.
use super::super::{learning::driver::capture_native, reference::ReferenceCursor};
use super::*;
use v2_runtime_core::SharedSettingsSnapshot;
mod intake;
use intake::Intake;
pub(super) struct SampledStudyDriver {
    settings: SharedSettingsSnapshot,
    started: u64,
    protocol: &'static str,
    pub study: Option<LiveProcedureStudy>,
    reference: ReferenceCursor,
    loss: Option<u64>,
    intake: Intake,
    last_model: Option<ArtifactDigest>,
    pub quality: serde_json::Value,
    pub native_at: Option<u64>,
    pub outages: super::outage_budget::OutageBudget,
}
fn reason(e: v2_analysis_contracts::StudyError) -> InputReason {
    match e {
        StudyError::Input(r) | StudyError::Evaluation(EvaluationError::Contract(r)) => r,
        StudyError::Evaluation(EvaluationError::ClockReversed) => InputReason::FutureInput,
        _ => InputReason::MissingProvenance,
    }
}
impl SampledStudyDriver {
    pub fn for_protocol(
        settings: SharedSettingsSnapshot,
        started: u64,
        protocol: &'static str,
    ) -> Result<Self, InputReason> {
        if !matches!(
            protocol,
            SAMPLED_LIVE_STUDY_VERSION | CALENDAR_LIVE_STUDY_VERSION
        ) {
            return Err(InputReason::WrongDefinition);
        }
        let mut driver = Self::new(settings, started);
        driver.protocol = protocol;
        Ok(driver)
    }
    pub fn new(settings: SharedSettingsSnapshot, started: u64) -> Self {
        Self {
            settings,
            started,
            protocol: SAMPLED_LIVE_STUDY_VERSION,
            study: None,
            reference: Default::default(),
            loss: None,
            intake: Default::default(),
            last_model: None,
            quality: serde_json::Value::Null,
            native_at: None,
            outages: Default::default(),
        }
    }
    pub fn suspend(&mut self, at: u64, r: InputReason) -> Result<(), InputReason> {
        self.intake.last_floor_us = Some(at);
        self.reference.suspend(at);
        if let Some(s) = self.study.as_mut().filter(|s| !s.terminal()) {
            s.suspend_reference(at, r).map_err(reason)?;
        }
        Ok(())
    }
    /// An unavailable current-authority read is distinct from market-source loss.
    pub fn authority_busy(&mut self, at: u64) -> Result<(), InputReason> {
        let _ = at; // Observation time is diagnostic only; no source/maturation clock is advanced.
        self.intake.authority_busy += 1;
        self.intake.last_blocker = Some("AUTHORITY_BUSY");
        Ok(())
    }
    pub fn diagnostics(&self) -> serde_json::Value {
        let mut value = self.intake.json();
        value["loss_epoch"] = serde_json::json!(self.loss);
        value["last_accepted_at_us"] = serde_json::json!(self.native_at);
        value["source_outages"] = self.outages.to_json();
        value
    }
    pub fn poll(
        &mut self,
        cache: &Mutex<LaneCache>,
        a: &CurrentAuthority,
        reader: &NativeReader,
        models: &ModelRegistry,
        mut clock: impl FnMut() -> u64,
    ) -> Result<Option<BaselineArtifact>, InputReason> {
        let now = clock();
        if !Arc::ptr_eq(&self.settings, &a.settings) {
            return Err(InputReason::ForeignSettings);
        }
        if now < self.started || now < a.assessed_at_us {
            // This read is unusable; prolonged absence is bounded by the 30s watchdog.
            self.intake.future_input("AUTHORITY_CLOCK_AHEAD");
            return Ok(None);
        }
        if self.study.is_none() && now - self.started > 30_000_000 {
            return Err(InputReason::WrongScope);
        }
        let epoch = reader.loss_epoch();
        let changed = self
            .loss
            .is_some_and(|old| epoch.is_some() && Some(old) != epoch);
        if epoch.is_none() {
            self.intake.producer_revoking += 1;
            self.intake.last_blocker = Some("PRODUCER_REVOCATION");
        }
        if changed {
            self.intake.producer_loss_changed += 1;
            self.intake.last_blocker = Some("PRODUCER_LOSS_CHANGED");
        }
        let lost = epoch.is_none() || self.loss.is_some_and(|old| Some(old) != epoch);
        if let Some(e) = epoch {
            self.loss = Some(e);
        }
        let fresh = now
            .checked_sub(a.source.received_at_us)
            .is_some_and(|age| age <= self.settings.candidate().stale_after_us);
        if !a.enabled || !fresh || a.source.validity != v2_runtime_core::BookValidity::Valid {
            self.intake.canonical_unsafe += 1;
            self.intake.last_blocker = Some("CANONICAL_SOURCE_UNSAFE");
        }
        if lost || !a.enabled || !fresh || a.source.validity != v2_runtime_core::BookValidity::Valid
        {
            self.suspend(now, InputReason::InvalidBook)?;
            if epoch.is_none()
                || !a.enabled
                || !fresh
                || a.source.validity != v2_runtime_core::BookValidity::Valid
            {
                return Ok(None);
            }
        }
        let (input, c) = match capture_native(cache, a, reader, &mut clock) {
            Ok(value) => value,
            Err(r) => {
                if r == InputReason::Capacity {
                    self.intake.capture_busy += 1;
                    self.intake.last_blocker = Some("NATIVE_OR_CACHE_BUSY");
                } else {
                    self.intake.capture_moved += 1;
                    self.intake.last_blocker = Some("NATIVE_CAPTURE_RECHECK");
                }
                if reader.loss_epoch() != epoch {
                    self.suspend(now, InputReason::Discontinuous)?;
                } else if matches!(r, InputReason::Capacity | InputReason::OutOfOrder) {
                    if let Some(s) = self.study.as_mut().filter(|s| !s.terminal()) {
                        s.advance_checked(now, &mut clock).map_err(reason)?;
                    }
                } else {
                    self.suspend(now, r)?;
                }
                if r == InputReason::FutureInput {
                    self.intake.future_input("NATIVE_CAPTURE_FUTURE_INPUT");
                    return Ok(None);
                }
                return Err(r);
            }
        };
        if reader.loss_epoch() != epoch {
            self.suspend(c.as_of_us, InputReason::Discontinuous)?;
            return Err(InputReason::OutOfOrder);
        }
        self.intake.candidate(&input);
        let Some(p) = input.context.as_ref() else {
            if self.intake.invalid_once(&input, &c)? {
                self.suspend(c.as_of_us, InputReason::MissingInput)?;
            }
            self.intake.last_blocker = Some("MISSING_REFERENCE");
            return Ok(None);
        };
        if !Arc::ptr_eq(&p.settings, &self.settings) {
            return Err(InputReason::ForeignSettings);
        }
        if !p.snapshot.fast.valid_book || p.snapshot.fast.mid_price.is_none() || p.source.is_none()
        {
            if self.intake.invalid_once(&input, &c)? {
                self.suspend(c.as_of_us, InputReason::InvalidBook)?;
            }
            self.intake.last_blocker = Some("INVALID_REFERENCE_PUBLICATION");
            return Ok(None);
        }
        let new_publication = self.reference.is_new(&input, &c)?;
        if new_publication {
            self.intake.candidate_new += 1;
        } else {
            self.intake.duplicate_or_pre_floor += 1;
        }
        if !new_publication
            && !self
                .study
                .as_ref()
                .is_some_and(|s| s.has_due_origin(c.as_of_us))
        {
            if let Some(s) = self.study.as_mut().filter(|s| !s.terminal()) {
                s.advance_checked(c.as_of_us, &mut clock).map_err(reason)?;
            }
            return Ok(None);
        }
        // The first real reference anchors time; warming metric eligibility never delays T.
        if self.study.is_none() {
            if c.as_of_us.saturating_sub(self.started) > 30_000_000 {
                return Err(InputReason::WrongScope);
            }
            let selected = v2_market_analysis::admit_analysis_inputs(input.clone(), &c)?;
            if selected.reference_reason != InputReason::None {
                return Err(selected.reference_reason);
            }
            let constructor = if self.protocol == CALENDAR_LIVE_STUDY_VERSION {
                FrozenStudyProtocol::calendar_live_clock
            } else {
                FrozenStudyProtocol::sampled_live_clock
            };
            let protocol = constructor(self.settings.clone(), c.as_of_us, 16 * 1024 * 1024)?;
            self.study = Some(LiveProcedureStudy::new(protocol).map_err(reason)?);
        }
        let model = models.lease(&self.settings, c.as_of_us);
        let archive = model
            .as_ref()
            .filter(|m| Some(m.model.artifact().digest()) != self.last_model)
            .map(|m| {
                self.last_model = Some(m.model.artifact().digest());
                m.model.artifact().artifact().clone()
            });
        let study = self.study.as_mut().unwrap();
        let result = if new_publication {
            study.observe(
                input.clone(),
                &c,
                model.as_ref().map(|m| &m.model),
                &mut clock,
            )
        } else {
            study.capture_current(
                input.clone(),
                &c,
                model.as_ref().map(|m| &m.model),
                &mut clock,
            )
        };
        if let Err(e) = result {
            self.intake.input_rejected += 1;
            self.intake.last_blocker = Some("STUDY_REFERENCE_REJECTED");
            let r = reason(e);
            if !matches!(
                r,
                InputReason::Stale
                    | InputReason::InvalidBook
                    | InputReason::MissingInput
                    | InputReason::FutureInput
                    | InputReason::GenerationChanged
            ) {
                return Err(r);
            }
            // A study-clock reversal fails this suspension too and stays terminal.
            self.suspend(c.as_of_us, r)?;
            match r {
                InputReason::FutureInput => {
                    self.intake.future_input("STUDY_REFERENCE_FUTURE_INPUT")
                }
                InputReason::GenerationChanged => self.intake.generation_changed(),
                _ => {}
            }
        } else if new_publication {
            self.native_at = Some(c.as_of_us);
            self.quality = export::native_quality(&input);
            self.intake.accepted();
        }
        // All native guards and model leases are released before the actor writes anything.
        drop(model);
        Ok(archive)
    }
}
#[cfg(test)]
#[path = "sampled_driver_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "reference_acceptance_spec.rs"]
mod reference_acceptance_spec;

#[cfg(test)]
#[path = "calendar_dispatch_spec.rs"]
mod calendar_dispatch_spec;

#[cfg(test)]
#[path = "future_input_spec.rs"]
mod future_input_spec;
