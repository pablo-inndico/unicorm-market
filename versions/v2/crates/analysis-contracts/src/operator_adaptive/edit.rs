use super::*;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AdaptiveEdit {
    Toggle,
    Cadence,
    Retention,
    Pairs,
}
impl AdaptiveEdit {
    /// Pure staged edit; the service also checks CLOSED under its control guard.
    pub fn prepare(
        self,
        mut p: AdaptiveModelPolicy,
        session_open: bool,
    ) -> Result<AdaptiveModelPolicy, String> {
        if session_open {
            return Err("adaptive settings locked while session OPEN".into());
        }
        fn next<T: Copy + PartialEq>(v: T, choices: &[T]) -> T {
            choices[(choices.iter().position(|x| *x == v).unwrap_or(0) + 1) % choices.len()]
        }
        match self {
            Self::Toggle => p.enabled = !p.enabled,
            Self::Cadence => {
                p.update_interval_us = next(
                    p.update_interval_us,
                    &[900_000_000, 1_800_000_000, 3_600_000_000],
                )
            }
            Self::Retention => {
                p.retention_us = next(
                    p.retention_us,
                    &[7_200_000_000, 14_400_000_000, 28_800_000_000],
                )
            }
            Self::Pairs => p.minimum_pairs = next(p.minimum_pairs, &[10, 20, 30]),
        }
        if !p.valid() {
            return Err("invalid adaptive policy".into());
        }
        Ok(p)
    }
}
pub fn encode_adaptive_edit(edit: AdaptiveEdit) -> Result<String, String> {
    Ok(format!(
        "ANALYSIS_EDIT|{}",
        serde_json::to_string(&crate::analysis_channel::AnalysisEdit::Adaptive(edit))
            .map_err(|e| e.to_string())?
    ))
}
pub fn decode_analysis_edit(wire: &str) -> Result<crate::analysis_channel::AnalysisEdit, String> {
    if wire.len() > 128 {
        return Err("oversized analytical edit".into());
    }
    serde_json::from_str(
        wire.strip_prefix("ANALYSIS_EDIT|")
            .ok_or("invalid analysis command")?,
    )
    .map_err(|e| e.to_string())
}
