use super::{SemanticOutcome, input::Inputs};
use crate::observation::{
    ObservationFamily, ObservationReplayError, replay_origin::LocalReplayOrigin,
};

/// The existing frozen replay order, with original clocks and namespace tie-break.
pub type ReplayCausalKey = (u64, u64, u16, u8, u64, (u8, u64));

/// A terminal replay stage; publication validation is separate from arithmetic.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SemanticReplayStage {
    Reference,
    OpenInterest,
    Liquidation,
    GlobalAccount,
    TopAccount,
    TopPosition,
    GlobalAccountPublication,
    TopAccountPublication,
    TopPositionPublication,
    RpiDepth,
    ExecutedTrade,
    BasisPublication,
    PremiumPublication,
    OiRelativePublication,
    OiMarkedPublication,
    RpiQuantityPublication,
    RpiSharePublication,
}

/// Physical row index in the returned family/native capture, never a sorted rank.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticReplayLocation {
    Observation {
        family: ObservationFamily,
        record_index: usize,
    },
    RpiRecord {
        record_index: usize,
    },
    ObservationLoss {
        family: ObservationFamily,
        loss_index: usize,
    },
    HistoricalDisposition {
        disposition_index: usize,
    },
}

/// One stage's first reported failure, preserving its legacy diagnostic verbatim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticDivergence {
    pub stage: SemanticReplayStage,
    pub error: ObservationReplayError,
    pub location: Option<SemanticReplayLocation>,
    pub causal_key: Option<ReplayCausalKey>,
}

/// Orders terminal stage failures, not every possible undiscovered bad input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticDivergenceOrder {
    /// No stage reported divergence; RecordedOnly limitations remain independent.
    Clean,
    /// Earliest reported failure, only when every reported failure is located.
    First { divergence_index: usize },
    /// At least one failure has no clocked origin. Known candidates remain visible.
    Unordered {
        earliest_located_index: Option<usize>,
    },
}

/// Offline diagnostics cannot establish live transport or publication authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticReplayDiagnostics {
    pub divergences: Vec<SemanticDivergence>,
    pub order: SemanticDivergenceOrder,
}

pub(super) struct LocatedOutcome<T> {
    pub outcome: SemanticOutcome<T>,
    pub record_index: Option<usize>,
}

pub(super) fn finish(divergences: Vec<SemanticDivergence>) -> SemanticReplayDiagnostics {
    let earliest = divergences
        .iter()
        .enumerate()
        .filter(|(_, d)| d.location.is_some() && d.causal_key.is_some())
        .min_by_key(|(_, d)| (d.causal_key, d.stage))
        .map(|(i, _)| i);
    let order = if divergences.is_empty() {
        SemanticDivergenceOrder::Clean
    } else if divergences
        .iter()
        .any(|d| d.location.is_none() || d.causal_key.is_none())
    {
        SemanticDivergenceOrder::Unordered {
            earliest_located_index: earliest,
        }
    } else {
        SemanticDivergenceOrder::First {
            divergence_index: earliest.expect("nonempty located failures"),
        }
    };
    SemanticReplayDiagnostics { divergences, order }
}

pub(super) struct DiagnosticsBuilder<'a> {
    inputs: &'a Inputs,
    divergences: Vec<SemanticDivergence>,
}

impl<'a> DiagnosticsBuilder<'a> {
    pub fn new(inputs: &'a Inputs) -> Self {
        Self {
            inputs,
            divergences: Vec::new(),
        }
    }

    pub fn report<T>(
        &mut self,
        stage: SemanticReplayStage,
        outcome: &SemanticOutcome<T>,
        location: Option<SemanticReplayLocation>,
    ) {
        let SemanticOutcome::Diverged(error) = outcome else {
            return;
        };
        let causal_key = location.and_then(|location| match location {
            SemanticReplayLocation::ObservationLoss { family, loss_index } => self
                .inputs
                .capture(family)
                .losses
                .get(loss_index)
                .filter(|loss| loss.receive_time_us != 0)
                .map(|loss| {
                    (
                        loss.receive_time_us,
                        loss.event_time_us,
                        family.code(),
                        2,
                        loss.source_generation,
                        (0, loss.provider_sequence),
                    )
                }),
            SemanticReplayLocation::HistoricalDisposition { disposition_index } => self
                .inputs
                .capture(ObservationFamily::HistoricalOpenInterest)
                .historical_dispositions
                .get(disposition_index)
                .filter(|d| d.receive_time_us != 0)
                .map(|d| {
                    (
                        d.receive_time_us,
                        d.period_end_us,
                        ObservationFamily::HistoricalOpenInterest.code(),
                        3,
                        d.source_generation,
                        (0, d.request_sequence),
                    )
                }),
            SemanticReplayLocation::Observation {
                family,
                record_index,
            } => self
                .inputs
                .capture(family)
                .records
                .get(record_index)
                .map(|r| r.namespaced_causal_order()),
            SemanticReplayLocation::RpiRecord { record_index } => self
                .inputs
                .rpi_capture
                .records
                .get(record_index)
                .filter(|record| {
                    !matches!(record,
                    crate::observation::rpi_depth::RpiDepthRecord::Loss(loss)
                        if loss.admission_time_us == 0)
                })
                .map(|r| super::rpi::native_entry(r, record_index).causal_key),
        });
        self.divergences.push(SemanticDivergence {
            stage,
            error: error.clone(),
            location,
            causal_key,
        });
    }

    pub fn finish(self) -> SemanticReplayDiagnostics {
        finish(self.divergences)
    }
}

#[cfg(test)]
#[path = "origins_spec.rs"]
mod spec;

/// Family dispatch carries typed evidence separately from existing public outcomes.
pub(super) struct FamilyOutcome<T> {
    pub outcome: SemanticOutcome<T>,
    pub location: Option<SemanticReplayLocation>,
}
impl<T> From<SemanticOutcome<T>> for FamilyOutcome<T> {
    fn from(outcome: SemanticOutcome<T>) -> Self {
        Self {
            outcome,
            location: None,
        }
    }
}
impl<T> FamilyOutcome<T> {
    pub fn diverged(
        error: ObservationReplayError,
        location: Option<SemanticReplayLocation>,
    ) -> Self {
        Self {
            outcome: SemanticOutcome::Diverged(error),
            location,
        }
    }
}

pub(super) fn map_origin(
    origin: Option<LocalReplayOrigin>,
    rows: &[SemanticReplayLocation],
    family: ObservationFamily,
) -> Option<SemanticReplayLocation> {
    origin.and_then(|origin| match origin {
        LocalReplayOrigin::Record(i) => rows.get(i).copied(),
        LocalReplayOrigin::Loss(loss_index) => {
            Some(SemanticReplayLocation::ObservationLoss { family, loss_index })
        }
        LocalReplayOrigin::HistoricalDisposition(disposition_index) => {
            Some(SemanticReplayLocation::HistoricalDisposition { disposition_index })
        }
    })
}

pub(super) fn family_origin(
    origin: Option<LocalReplayOrigin>,
    family: ObservationFamily,
) -> Option<SemanticReplayLocation> {
    match origin {
        Some(LocalReplayOrigin::Record(record_index)) => {
            Some(SemanticReplayLocation::Observation {
                family,
                record_index,
            })
        }
        other => map_origin(other, &[], family),
    }
}
