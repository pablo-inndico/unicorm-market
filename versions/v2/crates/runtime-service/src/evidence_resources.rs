//! Frozen process resource identity. No mutable Settings or raw replay reinterpretation.
use std::sync::OnceLock;
use v2_runtime_core::EvidenceResourcePolicy;
static POLICY: OnceLock<EvidenceResourcePolicy> = OnceLock::new();
fn parse(value: Option<&str>) -> Result<EvidenceResourcePolicy, &'static str> {
    match value {
        None | Some("legacy-v1") => Ok(EvidenceResourcePolicy::LegacyV1),
        Some("active-window-v1") => Ok(EvidenceResourcePolicy::ActiveWindowV1),
        _ => Err("UNKNOWN_EVIDENCE_RESOURCE_POLICY"),
    }
}
pub(crate) fn initialize() -> std::io::Result<()> {
    let value = std::env::var("V2_EVIDENCE_RESOURCE_POLICY").ok();
    let p = parse(value.as_deref()).map_err(std::io::Error::other)?;
    POLICY
        .set(p)
        .map_err(|_| std::io::Error::other("RESOURCE_POLICY_ALREADY_SET"))
}
pub(crate) fn get() -> EvidenceResourcePolicy {
    POLICY.get().copied().unwrap_or_default()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn active_flow_resource_selection_is_closed_and_legacy_remains_default() {
        assert_eq!(parse(None), Ok(EvidenceResourcePolicy::LegacyV1));
        assert_eq!(
            parse(Some("active-window-v1")),
            Ok(EvidenceResourcePolicy::ActiveWindowV1)
        );
        assert!(parse(Some("unbounded")).is_err());
    }
}
