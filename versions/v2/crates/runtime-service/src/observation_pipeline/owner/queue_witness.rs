//! Private OwnerPoint translation; no visibility or production observer changes.
use super::super::state::OwnerPoint;
use crate::observation_pipeline_spec::processing_timing_spec::queue_owner::{self as q, Activity};
use v2_runtime_core::SharedSettingsSnapshot;
pub(super) fn observe(settings: &SharedSettingsSnapshot, point: OwnerPoint) {
    let activity = match point {
        OwnerPoint::LoopStart => Activity::LoopStart,
        OwnerPoint::OrdinaryPopped => Activity::OrdinaryPopped,
        OwnerPoint::BeforeOrdinary => Activity::BeforeOrdinary,
        OwnerPoint::AfterOrdinary => Activity::AfterOrdinary,
        OwnerPoint::AuditPopped => Activity::AuditPopped,
        OwnerPoint::BeforeAudit => Activity::BeforeAudit,
        OwnerPoint::AfterAudit => Activity::AfterAudit,
        OwnerPoint::BeforeTimer => Activity::BeforeTimer,
        OwnerPoint::AfterTimer => Activity::AfterTimer,
        OwnerPoint::BeforeLoss => Activity::BeforeLoss,
        OwnerPoint::AfterLoss => Activity::AfterLoss,
        OwnerPoint::BeforeChildJoin => Activity::BeforeChildJoin,
        OwnerPoint::AfterChildJoin => Activity::AfterChildJoin,
    };
    q::owner_mark(settings, activity);
}
