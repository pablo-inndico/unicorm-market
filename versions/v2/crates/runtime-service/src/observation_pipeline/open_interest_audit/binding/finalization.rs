use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use v2_market_observation::ObservationFamily;

const SEALED: u64 = 1;
const FATAL: u64 = 2;
const ALL: u16 = (1 << ObservationFamily::ALL.len()) - 1;
const SHIFT: u32 = 2 + ObservationFamily::ALL.len() as u32;
const MAX_GENERATION: u64 = u64::MAX >> SHIFT;

/// Shared cut between failed-owner publication and clean recorder finalization.
/// One CAS serializes both; no mutex or allocation enters capture admission.
#[derive(Clone, Default)]
pub(super) struct FinalizationState(Arc<AtomicU64>);

/// Unique handoff capability: constructed only while the completed owned epoch
/// is removed by RetirementControl. Never Clone; decision survives close retry.
pub(crate) struct FinalizationPermit {
    state: FinalizationState,
    generation: u64,
    decision: Option<u16>,
}

impl FinalizationState {
    pub(super) fn next_generation(&self) -> Option<u64> {
        self.0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
                let generation = word >> SHIFT;
                (generation < MAX_GENERATION).then(|| {
                    ((generation + 1) << SHIFT)
                        | (word & FATAL)
                        | if word & FATAL != 0 {
                            u64::from(ALL) << 2
                        } else {
                            0
                        }
                })
            })
            .ok()
            .map(|previous| (previous >> SHIFT) + 1)
    }

    pub(super) fn fail(&self, affected: u16) {
        let _ = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
                Some(
                    word | FATAL
                        | if word & SEALED == 0 {
                            u64::from(affected & ALL) << 2
                        } else {
                            0
                        },
                )
            });
    }

    // Only the serialized binding handoff constructs this noncloneable permit.
    pub(super) fn permit(&self, generation: u64) -> FinalizationPermit {
        FinalizationPermit {
            state: self.clone(),
            generation,
            decision: None,
        }
    }
}

impl FinalizationPermit {
    /// Called only AFTER exclusive recorder ownership. This CAS is the clean
    /// cut. A later fatal signal cannot rewrite a sealed capture's decision.
    pub(crate) fn seal(&mut self, enabled: u16) -> u16 {
        if let Some(decision) = self.decision {
            return decision;
        }
        let mut word = self.state.0.load(Ordering::Acquire);
        let decision = loop {
            if word >> SHIFT != self.generation {
                break enabled;
            }
            if word & SEALED != 0 {
                break ((word >> 2) as u16) & ALL & enabled;
            }
            match self.state.0.compare_exchange_weak(
                word,
                word | SEALED,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break ((word >> 2) as u16) & ALL & enabled,
                Err(observed) => word = observed,
            }
        };
        self.decision = Some(decision);
        decision
    }
}

impl super::CaptureBindingAuthority {
    /// Publish before releasing any interrupted/discarded original binding.
    /// Ordinary writer errors must not call this owner-fatal protocol.
    pub(crate) fn fail_owner(&self, affected: u16) {
        self.finalization.fail(affected);
    }
}

#[cfg(test)]
#[path = "finalization_spec.rs"]
mod spec;
