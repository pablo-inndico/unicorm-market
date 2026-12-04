//! Structural agreement/membership checks only; never recompute market signs.
use super::*;
pub(super) fn row(
    v: &ExplanationView,
    row: &ExplanationRowView,
    k: usize,
    reason: InputReason,
    relation: ThesisRelation,
) -> Result<(), InputReason> {
    if row.model_input && reason != InputReason::None {
        return Err(InputReason::MissingInput);
    }
    if k != 1 && k != 4 {
        if reason == InputReason::None && relation != ThesisRelation::Context {
            return Err(InputReason::WrongDefinition);
        }
        return Ok(());
    }
    let expected = match v.agreement.as_deref() {
        Some("BID_HEAVY_WITH_BUYS" | "ASK_HEAVY_WITH_SELLS") => Some(ThesisRelation::Supporting),
        Some("CONFLICT") => Some(ThesisRelation::Conflicting),
        Some("NO_JOINT_DIRECTION") => Some(ThesisRelation::NonDirectional),
        _ => None,
    };
    if let Some(expected) = expected {
        if reason != InputReason::None || relation != expected {
            return Err(InputReason::WrongDefinition);
        }
    } else if reason == InputReason::None {
        let valid = match v.agreement.as_deref() {
            Some("UNAVAILABLE") => relation == ThesisRelation::Independent,
            None => {
                relation == ThesisRelation::Context && row.model_input && row.code == "MODEL_INPUT"
            }
            _ => false,
        };
        if !valid {
            return Err(InputReason::WrongDefinition);
        }
    }
    Ok(())
}
pub(super) fn joint(v: &ExplanationView) -> Result<(), InputReason> {
    match v.agreement.as_deref() {
        Some("UNAVAILABLE") if v.rows[1].reason == "NONE" && v.rows[4].reason == "NONE" => {
            Err(InputReason::WrongDefinition)
        }
        Some(
            "BID_HEAVY_WITH_BUYS" | "ASK_HEAVY_WITH_SELLS" | "CONFLICT" | "NO_JOINT_DIRECTION",
        ) if v.thesis_state != "ADVISORY" => Err(InputReason::WrongDefinition),
        None if v.thesis_state != "UNAVAILABLE" => Err(InputReason::WrongDefinition),
        _ => Ok(()),
    }
}
