use super::*;
use crate::{
    ObservationPolicy, OperatorCommand, OperatorPort, OperatorSnapshot,
    decode_global_account_policy, decode_global_account_policy_edit, encode_global_account_policy,
    encode_global_account_policy_edit,
};
fn view() -> GlobalAccountPolicyView {
    GlobalAccountPolicyView {
        schema_version: 1,
        assessed_at_us: 100,
        session: SessionState::Closed,
        runtime_supported: true,
        capture_enabled: true,
        staged_enabled: true,
        staged_poll_us: 300_000_000,
        staged_max_age_us: 600_000_000,
        applied_schema_version: Some(9),
        applied_revision: Some(7),
        applied_fingerprint: Some(11),
        applied_enabled: Some(false),
        applied_poll_us: Some(300_000_000),
        applied_max_age_us: Some(600_000_000),
        period_us: 300_000_000,
        runtime_policy: GlobalAccountRuntimePolicy::Disabled,
    }
}
const GOLDEN: &str =
    "PS1|1|100|C|1|1|1|300000000|600000000|9|7|11|0|300000000|600000000|300000000|1";
#[test]
fn policy_wire_keeps_staged_applied_identity_and_canonical_units() {
    let v = view();
    assert_eq!(encode_global_account_policy(&v).unwrap(), GOLDEN);
    assert_eq!(decode_global_account_policy(GOLDEN).unwrap(), v);
    assert_eq!(v.period_us, ObservationPolicy::POSITIONING_PERIOD_US);
}
#[test]
fn legacy_policy_never_invents_applied_operational_timings() {
    let mut v = view();
    v.applied_schema_version = Some(7);
    v.applied_enabled = Some(true);
    v.applied_poll_us = None;
    v.applied_max_age_us = None;
    v.runtime_policy = GlobalAccountRuntimePolicy::RequiresApply;
    assert_eq!(
        decode_global_account_policy(&encode_global_account_policy(&v).unwrap()).unwrap(),
        v
    );
}
#[test]
fn unapplied_profile_is_not_fabricated_as_runtime_off() {
    let mut v = view();
    v.applied_schema_version = None;
    v.applied_revision = None;
    v.applied_fingerprint = None;
    v.applied_enabled = None;
    v.applied_poll_us = None;
    v.applied_max_age_us = None;
    v.runtime_policy = GlobalAccountRuntimePolicy::Unapplied;
    assert_eq!(
        decode_global_account_policy(&encode_global_account_policy(&v).unwrap()).unwrap(),
        v
    );
}
#[test]
fn bad_versions_booleans_groups_field_counts_and_oversize_are_rejected() {
    for bad in [
        GOLDEN.replace("PS1", "PS2"),
        GOLDEN.replacen("|1|100|", "|2|100|", 1),
        GOLDEN.replacen("|C|1|", "|C|2|", 1),
        GOLDEN.to_owned() + "|extra",
        "x".repeat(513),
    ] {
        assert!(decode_global_account_policy(&bad).is_err());
    }
    let mut v = view();
    v.applied_fingerprint = None;
    assert!(encode_global_account_policy(&v).is_err());
    v = view();
    v.runtime_policy = GlobalAccountRuntimePolicy::RequiresApply;
    assert!(encode_global_account_policy(&v).is_err());
}
#[test]
fn typed_edit_tokens_are_stable_and_unknown_is_not_a_command() {
    for (edit, token) in [
        (GlobalAccountPolicyEdit::Toggle, "GLOBAL_ACCOUNT_TOGGLE"),
        (
            GlobalAccountPolicyEdit::CyclePoll,
            "GLOBAL_ACCOUNT_POLL_NEXT",
        ),
        (
            GlobalAccountPolicyEdit::CycleMaxAge,
            "GLOBAL_ACCOUNT_AGE_NEXT",
        ),
    ] {
        assert_eq!(encode_global_account_policy_edit(edit), token);
        assert_eq!(decode_global_account_policy_edit(token), Some(edit));
    }
    assert_eq!(decode_global_account_policy_edit("MARKET_TOGGLE"), None);
}
struct OldPort;
impl OperatorPort for OldPort {
    fn snapshot(&mut self) -> Result<OperatorSnapshot, String> {
        panic!("optional query must not call legacy snapshot")
    }
    fn execute(&mut self, _: OperatorCommand) -> Result<OperatorSnapshot, String> {
        panic!("read must never edit")
    }
}
#[test]
fn old_port_optional_read_is_explicitly_unsupported_without_side_effects() {
    assert!(
        OldPort
            .global_account_policy()
            .unwrap_err()
            .contains("unsupported")
    );
}
