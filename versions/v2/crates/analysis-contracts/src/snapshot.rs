use crate::*;

/// One immutable book result, reusable by the outer publication/TUI/predictor.
/// All children share the same actual input and COMPLETE Settings authority.
#[derive(Clone, Debug, PartialEq)]
pub struct BookAnalysisSnapshot {
    pub schema_version: u16,
    pub identity: BookIdentity,
    pub profile: DepthProfile,
    pub imbalance: BandImbalance,
    pub structure: BookStructureSnapshot,
    pub persistence: PersistenceSnapshot,
    pub recovery: RecoverySnapshot,
}
