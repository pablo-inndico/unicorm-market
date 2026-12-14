//! Optional native read seam in the EXISTING evidence owner; no source/calculation.
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};
use v2_analysis_contracts::*;
use v2_runtime_core::*;
#[path = "analysis_provider/budget.rs"]
mod budget;
#[path = "analysis_provider/lineage.rs"]
mod lineage;
#[path = "analysis_provider/owner.rs"]
mod owner;
#[path = "analysis_provider/sampled.rs"]
mod sampled;
pub use owner::NativeOwner;
/// Provider-owned overlap reserve inside the SAME whole-analysis budget.
pub const SOURCE_RESERVE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeFence {
    pub publication: u64,
    pub loss: u64,
}
struct Shared {
    publication: AtomicU64,
    loss: AtomicU64,
    revoking: AtomicUsize,
    metadata: RwLock<Option<Arc<Metadata>>>,
}
struct Metadata {
    fence: NativeFence,
    settings: SharedSettingsSnapshot,
    context: Option<ContextPublication>,
    executed: Option<EvidenceLineage>,
    liquidity: Option<EvidenceLineage>,
    revision: u64,
    calculated_at_us: u64,
    published_at_us: u64,
}
#[derive(Clone)]
pub struct NativeReader {
    shared: Arc<Shared>,
    native: Arc<RwLock<EvidenceSnapshot>>,
}
pub struct LossRevocation {
    shared: Arc<Shared>,
}
impl Drop for LossRevocation {
    fn drop(&mut self) {
        self.shared.revoking.fetch_sub(1, Ordering::Release);
    }
}
pub struct NativeRead {
    pub published_at_us: u64,
    pub fence: NativeFence,
    pub input: Arc<AnalysisInputView>,
    pub context: AnalysisReadContext,
}
impl NativeReader {
    pub fn new(native: Arc<RwLock<EvidenceSnapshot>>) -> Self {
        Self {
            native,
            shared: Arc::new(Shared {
                publication: AtomicU64::new(0),
                loss: AtomicU64::new(0),
                revoking: AtomicUsize::new(0),
                metadata: RwLock::new(None),
            }),
        }
    }
    pub fn supports(settings: &SharedSettingsSnapshot) -> bool {
        settings
            .requested_allocation_bytes()
            .is_some_and(|n| n <= SOURCE_RESERVE_BYTES / 8)
    }
    pub fn token(&self) -> u64 {
        self.shared.publication.load(Ordering::Acquire)
    }
    pub fn stable_fence(&self) -> Option<NativeFence> {
        let loss = self.shared.loss.load(Ordering::Acquire);
        let publication = self.token();
        if loss == u64::MAX
            || publication % 2 != 0
            || self.shared.revoking.load(Ordering::Acquire) != 0
            || loss != self.shared.loss.load(Ordering::Acquire)
        {
            return None;
        }
        Some(NativeFence { publication, loss })
    }
    /// Persistent loss authority remains readable during ordinary publication writes.
    /// None means a revocation is in flight; consumers must suspend endpoint candidates.
    pub fn loss_epoch(&self) -> Option<u64> {
        if self.shared.revoking.load(Ordering::Acquire) != 0 {
            return None;
        }
        let loss = self.shared.loss.load(Ordering::Acquire);
        if loss == u64::MAX
            || self.shared.revoking.load(Ordering::Acquire) != 0
            || loss != self.shared.loss.load(Ordering::Acquire)
        {
            return None;
        }
        Some(loss)
    }
    /// Immediate producer-visible revocation; separate from the single-writer token.
    pub fn revoke(&self) -> LossRevocation {
        self.shared.revoking.fetch_add(1, Ordering::AcqRel);
        let _ = self
            .shared
            .loss
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1));
        LossRevocation {
            shared: self.shared.clone(),
        }
    }
    pub fn read(&self, settings: &SharedSettingsSnapshot, now: u64) -> Option<NativeRead> {
        let fence = self.stable_fence()?;
        let meta = self.shared.metadata.try_read().ok()?.as_ref()?.clone();
        if meta.fence != fence || !Arc::ptr_eq(&meta.settings, settings) {
            return None;
        }
        let native = self.native.try_read().ok()?;
        if !budget::admits_copy(&native)
            || native.revision != meta.revision
            || native.generated_at_us != meta.calculated_at_us
            || native.source_revision != settings.revision()
            || native.source_fingerprint != settings.fingerprint()
        {
            return None;
        }
        let evidence = EvidencePublication {
            settings: settings.clone(),
            snapshot: Arc::new(native.clone()),
            executed: meta.executed.clone(),
            liquidity: meta.liquidity.clone(),
        };
        drop(native);
        if self.stable_fence()? != fence {
            return None;
        }
        let mut sources = Vec::with_capacity(3);
        if let Some(s) = meta.context.as_ref().and_then(|p| p.source.as_ref()) {
            sources.push(s.current.clone());
        }
        for s in [&meta.executed, &meta.liquidity].into_iter().flatten() {
            sources.push(s.current.current.clone());
        }
        let input = Arc::new(AnalysisInputView {
            schema_version: 1,
            measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            settings: settings.clone(),
            assessed_at_us: now,
            context: meta.context.clone(),
            evidence: Some(evidence),
            book: None,
        });
        let bytes = input.requested_owned_bytes()?;
        if bytes.saturating_add(EXPLANATION_SCRATCH_BYTES) > ANALYSIS_TOTAL_BYTES {
            return None;
        }
        Some(NativeRead {
            fence,
            published_at_us: meta.published_at_us,
            input,
            context: AnalysisReadContext {
                settings: settings.clone(),
                as_of_us: now,
                sources,
                available_bytes: ANALYSIS_TOTAL_BYTES,
            },
        })
    }
}

#[cfg(test)]
#[path = "analysis_provider/repair_spec.rs"]
mod repair_spec;
