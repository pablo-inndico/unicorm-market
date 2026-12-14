//! Accepted procedure authority decorates only the exact privately owned active model.
use super::*;
#[path = "qualification_gate.rs"]
mod gate;
impl ModelRegistry {
    pub(super) fn retire_qualified(s: &mut State) {
        if let Some((_, m)) = s.qualified.take() {
            if Arc::strong_count(&m) > 1 || Arc::strong_count(m.artifact()) > 1 {
                s.qualified_retired = Arc::downgrade(m.artifact());
            }
        }
    }
    pub fn admit_procedure(
        &self,
        proof: Arc<crate::ProcedureQualification>,
        at: UnixMicros,
    ) -> Result<u64, InputReason> {
        proof.validate(proof.settings(), at)?;
        let mut s = self.state.try_write().map_err(|_| InputReason::Capacity)?;
        if !s
            .settings
            .as_ref()
            .is_some_and(|x| Arc::ptr_eq(x, proof.settings()))
        {
            return Err(InputReason::ForeignSettings);
        }
        if let Some(old) = &s.qualification {
            return if old.digest() == proof.digest() {
                Ok(s.epoch)
            } else {
                Err(InputReason::WrongModel)
            };
        }
        s.qualification = Some(proof);
        Ok(s.epoch)
    }
    /// Nonwaiting. No caller can substitute an arbitrary same-policy artifact.
    pub fn qualified_lease(
        &self,
        settings: &SharedSettingsSnapshot,
        at: UnixMicros,
    ) -> Option<ModelLease> {
        let (active, proof, epoch) = {
            let s = self.state.try_read().ok()?;
            if !s
                .settings
                .as_ref()
                .is_some_and(|x| Arc::ptr_eq(x, settings))
            {
                return None;
            }
            let proof = s.qualification.clone()?;
            proof.validate(settings, at).ok()?;
            let active = s.active.clone()?;
            active.artifact().validate_at(settings, at).ok()?;
            if let Some((digest, model)) = &s.qualified {
                if *digest == active.artifact().digest() {
                    model.artifact().validate_at(settings, at).ok()?;
                    return Some(ModelLease {
                        epoch: s.epoch,
                        model: model.clone(),
                    });
                }
            }
            if s.qualified_retired.strong_count() > 0 {
                return None;
            }
            (active, proof, s.epoch)
        };
        let _credit = gate::PreparationGate::enter(&self.qualification_work)?;
        let model = crate::qualify_procedure_model(&active, &proof, at, MODEL_CREDIT).ok()?;
        let mut s = self.state.try_write().ok()?;
        if s.epoch != epoch
            || !s.active.as_ref().is_some_and(|m| Arc::ptr_eq(m, &active))
            || !s
                .qualification
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(p, &proof))
        {
            return None;
        }
        if s.qualified.is_some() {
            return None;
        }
        s.qualified = Some((active.artifact().digest(), model.clone()));
        Some(ModelLease {
            epoch: s.epoch,
            model,
        })
    }
}
