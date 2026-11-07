use crate::EvidenceAuthority;

pub const EVIDENCE_QUALITY_SCHEMA_VERSION: u16 = 1;

/// Measured facts used by every evidence-family authority policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvidenceQuality {
    pub schema_version: u16,
    pub freshness_us: u64,
    pub observation_span_us: u64,
    pub temporal_coverage_bps: u64,
    pub sample_coverage_bps: u64,
    pub rank_coverage_bps: u64,
    pub sequence_continuous: bool,
    pub cross_source_skew_us: Option<u64>,
    pub warmup_complete: bool,
    pub source_limited: bool,
    pub loss_count: u64,
}

impl Default for EvidenceQuality {
    fn default() -> Self {
        Self {
            schema_version: EVIDENCE_QUALITY_SCHEMA_VERSION,
            freshness_us: 0,
            observation_span_us: 0,
            temporal_coverage_bps: 0,
            sample_coverage_bps: 0,
            rank_coverage_bps: 0,
            sequence_continuous: false,
            cross_source_skew_us: None,
            warmup_complete: false,
            source_limited: false,
            loss_count: 0,
        }
    }
}

/// Pure family policy. It classifies quality and never creates direction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvidenceAuthorityPolicy {
    pub freshness_budget_us: u64,
    pub minimum_temporal_coverage_bps: u64,
    pub minimum_sample_coverage_bps: u64,
    pub minimum_rank_coverage_bps: u64,
    pub maximum_cross_source_skew_us: Option<u64>,
}

/// Pure classification result with the first policy fact that limits use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvidenceAuthorityAssessment {
    pub authority: EvidenceAuthority,
    pub reason: &'static str,
}

impl EvidenceAuthorityAssessment {
    #[must_use]
    pub fn explain(self, model_limitation: &str) -> String {
        format!("{}; model limitation: {model_limitation}", self.reason)
    }
}

impl EvidenceAuthorityPolicy {
    #[must_use]
    pub fn classify(self, quality: EvidenceQuality) -> EvidenceAuthority {
        self.assess(quality).authority
    }

    #[must_use]
    pub fn assess(self, quality: EvidenceQuality) -> EvidenceAuthorityAssessment {
        if !quality.sequence_continuous || quality.loss_count > 0 {
            return assessment(
                EvidenceAuthority::Unavailable,
                "sequence continuity or loss lineage is incomplete",
            );
        }
        if quality.freshness_us > self.freshness_budget_us {
            return assessment(EvidenceAuthority::Stale, "source freshness budget exceeded");
        }
        if self
            .maximum_cross_source_skew_us
            .zip(quality.cross_source_skew_us)
            .is_some_and(|(maximum, observed)| observed > maximum)
        {
            return assessment(
                EvidenceAuthority::Unavailable,
                "cross-source skew exceeds policy",
            );
        }
        if !quality.warmup_complete
            || quality.temporal_coverage_bps < self.minimum_temporal_coverage_bps
            || quality.sample_coverage_bps < self.minimum_sample_coverage_bps
        {
            return assessment(
                EvidenceAuthority::Warming,
                "warm-up or requested-window coverage is incomplete",
            );
        }
        if quality.source_limited || quality.rank_coverage_bps < self.minimum_rank_coverage_bps {
            return assessment(
                EvidenceAuthority::Partial,
                "source scope or rank coverage is partial",
            );
        }
        assessment(
            EvidenceAuthority::Authoritative,
            "freshness, continuity, warm-up, and coverage policy satisfied",
        )
    }
}

const fn assessment(
    authority: EvidenceAuthority,
    reason: &'static str,
) -> EvidenceAuthorityAssessment {
    EvidenceAuthorityAssessment { authority, reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> EvidenceAuthorityPolicy {
        EvidenceAuthorityPolicy {
            freshness_budget_us: 1_000,
            minimum_temporal_coverage_bps: 9_000,
            minimum_sample_coverage_bps: 9_000,
            minimum_rank_coverage_bps: 9_000,
            maximum_cross_source_skew_us: Some(100),
        }
    }

    #[test]
    fn fresh_but_short_evidence_is_warming_not_authoritative() {
        let quality = EvidenceQuality {
            freshness_us: 10,
            sequence_continuous: true,
            temporal_coverage_bps: 1_000,
            sample_coverage_bps: 10_000,
            rank_coverage_bps: 10_000,
            ..EvidenceQuality::default()
        };
        assert_eq!(policy().classify(quality), EvidenceAuthority::Warming);
    }

    #[test]
    fn source_limitation_survives_full_measured_coverage() {
        let quality = EvidenceQuality {
            freshness_us: 10,
            sequence_continuous: true,
            temporal_coverage_bps: 10_000,
            sample_coverage_bps: 10_000,
            rank_coverage_bps: 10_000,
            warmup_complete: true,
            source_limited: true,
            ..EvidenceQuality::default()
        };
        assert_eq!(policy().classify(quality), EvidenceAuthority::Partial);
        assert_eq!(
            policy().assess(quality).reason,
            "source scope or rank coverage is partial"
        );
    }

    #[test]
    fn every_authority_result_carries_a_stable_reason() {
        let quality = EvidenceQuality {
            freshness_us: 10,
            sequence_continuous: true,
            temporal_coverage_bps: 10_000,
            sample_coverage_bps: 10_000,
            rank_coverage_bps: 10_000,
            warmup_complete: true,
            ..EvidenceQuality::default()
        };
        let result = policy().assess(quality);
        assert_eq!(result.authority, EvidenceAuthority::Authoritative);
        assert_eq!(
            result.reason,
            "freshness, continuity, warm-up, and coverage policy satisfied"
        );
    }
}
