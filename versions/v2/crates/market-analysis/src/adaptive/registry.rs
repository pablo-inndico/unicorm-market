use super::*;
use std::sync::{RwLock, RwLockReadGuard, Weak};
const MODEL_CREDIT: usize = 512 * 1024;
pub const MODEL_RESERVE_BYTES: usize = 3 * MODEL_CREDIT;
#[derive(Clone, Debug)]
pub struct ModelLease {
    pub epoch: u64,
    pub model: Arc<BaselineEstimator>,
}
#[derive(Default)]
struct State {
    epoch: u64,
    settings: Option<SharedSettingsSnapshot>,
    active: Option<Arc<BaselineEstimator>>,
    previous: Option<Arc<BaselineEstimator>>,
    retired: [Weak<PreparedBaseline>; 2],
    status: Option<ModelLifecycle>,
    qualification: Option<Arc<crate::ProcedureQualification>>,
    qualified: Option<(ArtifactDigest, Arc<BaselineEstimator>)>,
    qualified_retired: Weak<PreparedBaseline>,
}
#[derive(Default)]
pub struct ModelRegistry {
    state: RwLock<State>,
    qualification_work: std::sync::atomic::AtomicBool,
}
pub struct ModelEpochGuard<'a> {
    _guard: RwLockReadGuard<'a, State>,
}
impl ModelRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    /// Nonwaiting epoch changes revoke old-model completion, not Settings itself.
    pub fn reset(&self, settings: SharedSettingsSnapshot) -> Result<u64, InputReason> {
        let mut s = self.state.try_write().map_err(|_| InputReason::Capacity)?;
        if s.settings
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, &settings))
        {
            return Ok(s.epoch);
        }
        let epoch = s.epoch.checked_add(1).ok_or(InputReason::Capacity)?;
        for model in [s.active.take(), s.previous.take()].into_iter().flatten() {
            if Arc::strong_count(&model) > 1 || Arc::strong_count(model.artifact()) > 1 {
                let slot = s
                    .retired
                    .iter_mut()
                    .find(|w| w.strong_count() == 0)
                    .ok_or(InputReason::Capacity)?;
                *slot = Arc::downgrade(model.artifact());
            }
        }
        s.epoch = epoch;
        Self::retire_qualified(&mut s);
        s.qualification = None;
        s.settings = Some(settings.clone());
        s.status = Some(ModelLifecycle::new(settings, 0));
        Ok(epoch)
    }
    pub fn epoch(&self) -> Option<u64> {
        self.state.try_read().ok().map(|s| s.epoch)
    }
    pub fn guard_epoch(&self, expected: u64) -> Option<ModelEpochGuard<'_>> {
        let guard = self.state.try_read().ok()?;
        if guard.epoch != expected {
            return None;
        }
        Some(ModelEpochGuard { _guard: guard })
    }
    pub fn training_available(&self) -> bool {
        self.state
            .try_read()
            .is_ok_and(|s| s.retired.iter().all(|w| w.strong_count() == 0))
    }
    /// OFF removes no credit while an earlier active/rollback/artifact lease survives.
    pub fn reserve_for(&self, settings: &SharedSettingsSnapshot) -> usize {
        let Ok(s) = self.state.try_read() else {
            return MODEL_RESERVE_BYTES + 2 * MODEL_CREDIT;
        };
        let work = self
            .qualification_work
            .load(std::sync::atomic::Ordering::Acquire);
        let extra = if work
            || s.qualification.is_some()
            || s.qualified.is_some()
            || s.qualified_retired.strong_count() > 0
        {
            2 * MODEL_CREDIT
        } else {
            0
        };
        if settings.candidate().adaptive_model.enabled {
            return MODEL_RESERVE_BYTES + extra;
        }
        match &*s {
            s if !work
                && s.active.is_none()
                && s.previous.is_none()
                && s.qualification.is_none()
                && s.qualified.is_none()
                && s.qualified_retired.strong_count() == 0
                && s.retired.iter().all(|w| w.strong_count() == 0)
                && s.settings
                    .as_ref()
                    .is_none_or(|p| !p.candidate().adaptive_model.enabled) =>
            {
                0
            }
            _ => MODEL_RESERVE_BYTES + extra,
        }
    }
    pub fn retire_expired(&self, at: UnixMicros) -> Result<bool, InputReason> {
        let mut s = self.state.try_write().map_err(|_| InputReason::Capacity)?;
        if s.active
            .as_ref()
            .is_none_or(|m| at <= m.artifact().artifact().valid_until_us)
        {
            return Ok(false);
        }
        let epoch = s.epoch.checked_add(1).ok_or(InputReason::Capacity)?;
        Self::retire_qualified(&mut s);
        for model in [s.active.take(), s.previous.take()].into_iter().flatten() {
            if Arc::strong_count(&model) > 1 || Arc::strong_count(model.artifact()) > 1 {
                let slot = s
                    .retired
                    .iter_mut()
                    .find(|w| w.strong_count() == 0)
                    .ok_or(InputReason::Capacity)?;
                *slot = Arc::downgrade(model.artifact());
            }
        }
        s.epoch = epoch;
        Ok(true)
    }
    pub fn lease(&self, settings: &SharedSettingsSnapshot, at: UnixMicros) -> Option<ModelLease> {
        let s = self.state.try_read().ok()?;
        if !s
            .settings
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, settings))
        {
            return None;
        }
        let model = s.active.as_ref()?;
        model.artifact().validate_at(settings, at).ok()?;
        Some(ModelLease {
            epoch: s.epoch,
            model: model.clone(),
        })
    }
    pub fn status(&self, settings: &SharedSettingsSnapshot) -> Option<ModelLifecycle> {
        let s = self.state.try_read().ok()?;
        if !s
            .settings
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, settings))
        {
            return None;
        }
        s.status.clone().map(|mut v| {
            v.epoch = s.epoch;
            v.active_id = s.active.as_ref().map(|m| m.artifact().digest());
            v
        })
    }
    pub fn publish_status(&self, mut v: ModelLifecycle) -> Result<(), InputReason> {
        let mut s = self.state.try_write().map_err(|_| InputReason::Capacity)?;
        if !s
            .settings
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, &v.settings))
        {
            return Err(InputReason::ForeignSettings);
        }
        v.epoch = s.epoch;
        v.active_id = s.active.as_ref().map(|m| m.artifact().digest());
        s.status = Some(v);
        Ok(())
    }
    fn checked_model(m: &Arc<BaselineEstimator>, at: UnixMicros) -> Result<(), InputReason> {
        if m.manifest().admission.is_some() {
            return Err(InputReason::NotAdmitted);
        }
        m.artifact().validate_at(m.settings(), at)?;
        if m.requested_bytes().is_none_or(|b| b > MODEL_CREDIT) {
            return Err(InputReason::Capacity);
        }
        Ok(())
    }
    /// Bootstraps only a SHADOW B0 reference, never a production admission.
    pub fn install_reference(
        &self,
        model: Arc<BaselineEstimator>,
        at: UnixMicros,
    ) -> Result<ModelLease, InputReason> {
        Self::checked_model(&model, at)?;
        if model.manifest().identity.kind != BaselineModel::B0 {
            return Err(InputReason::WrongModel);
        }
        let mut s = self.state.try_write().map_err(|_| InputReason::Capacity)?;
        if !s
            .settings
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, model.settings()))
        {
            return Err(InputReason::ForeignSettings);
        }
        if s.active.is_some() || s.retired.iter().any(|w| w.strong_count() > 0) {
            return Err(InputReason::Capacity);
        }
        s.epoch = s.epoch.checked_add(1).ok_or(InputReason::Capacity)?;
        s.active = Some(model.clone());
        Ok(ModelLease {
            epoch: s.epoch,
            model,
        })
    }
    /// Atomic whole SHADOW replacement with original parent and terminal trial.
    pub fn promote(&self, t: &CandidateTrial, at: UnixMicros) -> Result<ModelLease, InputReason> {
        if t.decision() != TrialDecision::Promote || t.completed_at().is_none_or(|x| x > at) {
            return Err(InputReason::NotAdmitted);
        }
        Self::checked_model(&t.candidate, at)?;
        let mut s = self.state.try_write().map_err(|_| InputReason::Capacity)?;
        if !s
            .settings
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, t.candidate.settings()))
        {
            return Err(InputReason::ForeignSettings);
        }
        if s.epoch != t.parent.epoch
            || !s
                .active
                .as_ref()
                .is_some_and(|a| Arc::ptr_eq(a, &t.parent.model))
        {
            return Err(InputReason::OutOfOrder);
        }
        if s.previous
            .as_ref()
            .is_some_and(|p| Arc::strong_count(p) > 1 || Arc::strong_count(p.artifact()) > 1)
            || s.retired.iter().any(|w| w.strong_count() > 0)
        {
            return Err(InputReason::Capacity);
        }
        let epoch = s.epoch.checked_add(1).ok_or(InputReason::Capacity)?;
        Self::retire_qualified(&mut s);
        s.previous = s.active.take();
        s.active = Some(t.candidate.clone());
        s.epoch = epoch;
        Ok(ModelLease {
            epoch,
            model: t.candidate.clone(),
        })
    }
}
#[path = "registry/qualification.rs"]
mod qualification;
