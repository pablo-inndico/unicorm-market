//! Conservative requested retention, including full Settings and unused native families.
use crate::*;
use std::sync::Arc;
use v2_runtime_core::EvidenceFamilySnapshot;
fn family(f: &EvidenceFamilySnapshot) -> Option<usize> {
    if f.metrics.len() > 64 {
        return None;
    }
    let mut n = f
        .metrics
        .capacity()
        .checked_mul(std::mem::size_of::<v2_runtime_core::EvidenceMetric>())?;
    for size in [
        f.source.capacity(),
        f.limitation.capacity(),
        f.definition_version.capacity(),
    ] {
        n = n.checked_add(size)?;
    }
    for m in &f.metrics {
        n = n.checked_add(m.name.capacity())?;
    }
    Some(n)
}
fn stamp(s: &SourceStamp) -> usize {
    std::mem::size_of::<SourceStamp>()
        + 16
        + s.current.instrument.capacity()
        + s.current.route.capacity()
}
impl AnalysisInputView {
    /// Includes retained input storage; callers add selection/scratch and other lane owners.
    pub fn requested_owned_bytes(&self) -> Option<usize> {
        let mut n = std::mem::size_of::<Self>() + 16;
        let mut settings = vec![&self.settings];
        if let Some(c) = &self.context {
            settings.push(&c.settings);
            n = n.checked_add(std::mem::size_of::<v2_runtime_core::ContextSnapshot>() + 16)?;
            if let Some(p) = &c.sampled {
                settings.push(&p.settings);
                n = n.checked_add(std::mem::size_of::<SampledContextProof>() + 16)?;
                if !Arc::ptr_eq(&p.context, &c.snapshot) {
                    n = n.checked_add(
                        std::mem::size_of::<v2_runtime_core::ContextSnapshot>() + 16,
                    )?;
                }
            }
            if let Some(s) = &c.source {
                n = n.checked_add(stamp(s))?;
            }
        }
        if let Some(e) = &self.evidence {
            settings.push(&e.settings);
            n = n.checked_add(std::mem::size_of::<v2_runtime_core::EvidenceSnapshot>() + 16)?;
            for f in [
                &e.snapshot.executed_flow,
                &e.snapshot.liquidity,
                &e.snapshot.derivatives,
                &e.snapshot.forced_flow,
                &e.snapshot.spot_perpetual,
                &e.snapshot.volatility_activity,
            ] {
                n = n.checked_add(family(f)?)?;
            }
            for lineage in [&e.executed, &e.liquidity].into_iter().flatten() {
                n = n.checked_add(stamp(&lineage.current))?;
                if let Some(p) = &lineage.previous {
                    n = n.checked_add(stamp(p))?;
                }
            }
        }
        if let Some(b) = &self.book {
            n = n.checked_add(b.requested_owned_bytes())?;
            for id in [
                &b.identity,
                &b.profile.identity,
                &b.imbalance.identity,
                &b.structure.identity,
                &b.persistence.identity,
                &b.recovery.identity,
                &b.recovery.anchor,
            ] {
                settings.push(&id.settings);
            }
            if let Some(id) = &b.recovery.previous {
                settings.push(&id.settings);
            }
        }
        for (k, s) in settings.iter().enumerate() {
            if !settings[..k].iter().any(|other| Arc::ptr_eq(s, other)) {
                n = n
                    .checked_add(16)?
                    .checked_add(s.requested_allocation_bytes()?)?;
            }
        }
        Some(n)
    }
}
