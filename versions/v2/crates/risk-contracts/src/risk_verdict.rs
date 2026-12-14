//! `RiskVerdict`: the immutable, expiring record of one Entry Risk assessment.
use crate::{CandidateCostPlan, EntryAssessment, RULE_COUNT, RuleOutcome, VerdictClass};
use std::sync::Arc;
use v2_runtime_core::{DurationMicros, SharedSettingsSnapshot, UnixMicros};

/// Policy identity of the entry rule catalogue.
pub const ENTRY_RISK_POLICY_VERSION: &str = "entry-risk-rules-v1";

/// Why no assessment could be delivered. The entry stays blocked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerdictUnavailable {
    /// The assessment finished after its deadline and was discarded.
    DeadlineMissed,
    /// A rule panicked; the lane contained it.
    RuleFault,
}

/// Typed reason a verdict can no longer be used.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerdictValidationError {
    ForeignSettings,
    ForeignCostPlan,
    Expired,
    TimeBeforeAssessment,
}

/// Entry authority carried by a verdict. Risk never grants entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryAuthority {
    NotGranted,
}

/// Shared by `Arc`. Retains the SAME Settings and cost plan it assessed.
#[derive(Debug)]
pub struct RiskVerdict {
    settings: SharedSettingsSnapshot,
    cost_plan: Option<Arc<CandidateCostPlan>>,
    outcomes: Option<[RuleOutcome; RULE_COUNT]>,
    class: VerdictClass,
    unavailable: Option<VerdictUnavailable>,
    assessed_at_us: UnixMicros,
    expires_at_us: UnixMicros,
    latency_us: DurationMicros,
}

impl RiskVerdict {
    /// Seals a completed assessment. Expiry is the minimum of the original
    /// validities (candidate and plan); it is never renewed.
    pub fn seal(
        settings: SharedSettingsSnapshot,
        cost_plan: Option<Arc<CandidateCostPlan>>,
        assessment: EntryAssessment,
        candidate_expires_at_us: UnixMicros,
        latency_us: DurationMicros,
    ) -> Result<Arc<Self>, VerdictValidationError> {
        if cost_plan
            .as_ref()
            .is_some_and(|plan| !Arc::ptr_eq(plan.settings(), &settings))
        {
            return Err(VerdictValidationError::ForeignSettings);
        }
        let expires_at_us = cost_plan.as_ref().map_or(candidate_expires_at_us, |plan| {
            plan.expires_at_us().min(candidate_expires_at_us)
        });
        if assessment.assessed_at_us > expires_at_us {
            return Err(VerdictValidationError::Expired);
        }
        Ok(Arc::new(Self {
            settings,
            cost_plan,
            outcomes: Some(assessment.outcomes),
            class: assessment.class,
            unavailable: None,
            assessed_at_us: assessment.assessed_at_us,
            expires_at_us,
            latency_us,
        }))
    }
    /// A verdict that carries no rule table and blocks the entry.
    pub fn unavailable(
        settings: SharedSettingsSnapshot,
        reason: VerdictUnavailable,
        assessed_at_us: UnixMicros,
        latency_us: DurationMicros,
    ) -> Arc<Self> {
        Arc::new(Self {
            settings,
            cost_plan: None,
            outcomes: None,
            class: VerdictClass::Unavailable,
            unavailable: Some(reason),
            assessed_at_us,
            expires_at_us: assessed_at_us,
            latency_us,
        })
    }
    /// Requalifies for a consumer. Never renews, never mutates.
    pub fn validate(
        &self,
        settings: &SharedSettingsSnapshot,
        cost_plan: Option<&Arc<CandidateCostPlan>>,
        now_us: UnixMicros,
    ) -> Result<(), VerdictValidationError> {
        if !Arc::ptr_eq(&self.settings, settings) {
            return Err(VerdictValidationError::ForeignSettings);
        }
        let same_plan = match (&self.cost_plan, cost_plan) {
            (Some(own), Some(presented)) => Arc::ptr_eq(own, presented),
            (None, None) => true,
            _ => false,
        };
        if !same_plan {
            return Err(VerdictValidationError::ForeignCostPlan);
        }
        if now_us < self.assessed_at_us {
            return Err(VerdictValidationError::TimeBeforeAssessment);
        }
        if now_us > self.expires_at_us {
            return Err(VerdictValidationError::Expired);
        }
        Ok(())
    }
    pub fn class(&self) -> VerdictClass {
        self.class
    }
    /// `Approved` only means "Risk does not veto". Entry is never granted here.
    pub fn entry_authority(&self) -> EntryAuthority {
        EntryAuthority::NotGranted
    }
    pub fn outcomes(&self) -> Option<&[RuleOutcome; RULE_COUNT]> {
        self.outcomes.as_ref()
    }
    pub fn unavailable_reason(&self) -> Option<VerdictUnavailable> {
        self.unavailable
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn cost_plan(&self) -> Option<&Arc<CandidateCostPlan>> {
        self.cost_plan.as_ref()
    }
    pub fn assessed_at_us(&self) -> UnixMicros {
        self.assessed_at_us
    }
    pub fn expires_at_us(&self) -> UnixMicros {
        self.expires_at_us
    }
    pub fn latency_us(&self) -> DurationMicros {
        self.latency_us
    }
    pub fn policy_version(&self) -> &'static str {
        ENTRY_RISK_POLICY_VERSION
    }
}
