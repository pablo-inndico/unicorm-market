use super::{LiquidationQualityInputs, LiquidationRecordContext};
use crate::observation::ObservationRecord;
use crate::observation::replay_origin::{LocalReplayOrigin as Origin, locate};
use v2_market_observation::{ObservationFamily, ObservationPayload, liquidation::*};
use v2_runtime_core::SharedSettingsSnapshot;
#[path = "replay_compare.rs"]
mod compare;
#[path = "replay_quality.rs"]
mod quality;

/// First contextual input where source-owned semantic reconstruction diverges.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiquidationReplayError {
    pub first_divergent_input: String,
    pub reason: String,
}
fn error(ordinal: u64, field: &str, reason: &str) -> LiquidationReplayError {
    LiquidationReplayError {
        first_divergent_input: format!("liquidation/{ordinal}/{field}"),
        reason: reason.into(),
    }
}

/// Cold independent reconstruction with the complete immutable applied Settings.
/// It never installs persisted totals or restores an old session into live state.
pub struct LiquidationReplay {
    settings: SharedSettingsSnapshot,
    reducer: LiquidationReducer,
    generation: u64,
    missing_at_us: u64,
    invalid_at_us: u64,
    ordinal: u64,
    latest: LiquidationWindowView,
    last_refresh: Option<u64>,
    last_quality: Option<LiquidationQualityInputs>,
    history: quality::TrackerHistory,
    failed: bool,
}
impl LiquidationReplay {
    /// Construct an off-path replay owner; allocation/policy failure is explicit.
    pub fn new(settings: &SharedSettingsSnapshot) -> Result<Self, LiquidationReplayError> {
        let policy = &settings.candidate().observation_policy;
        if !policy.forced_liquidation_bridge {
            return Err(error(0, "settings", "liquidation source is disabled"));
        }
        let reducer = LiquidationReducer::new(
            settings.operation_profile().policy.fast_window_us,
            policy
                .liquidation_queue_capacity
                .saturating_mul(256)
                .min(MAX_LIQUIDATION_SAMPLES),
        )
        .ok_or_else(|| {
            error(
                0,
                "settings",
                "invalid policy or reducer allocation failure",
            )
        })?;
        Ok(Self {
            settings: settings.clone(),
            latest: reducer.view(),
            reducer,
            generation: 0,
            missing_at_us: 0,
            invalid_at_us: 0,
            ordinal: 0,
            last_refresh: None,
            last_quality: None,
            history: quality::TrackerHistory::default(),
            failed: false,
        })
    }
    /// Verify the next consecutive material assessment, beginning at ordinal one.
    /// Any divergence permanently invalidates this replay instance.
    pub fn apply(
        &mut self,
        row: &ObservationRecord,
    ) -> Result<LiquidationWindowView, LiquidationReplayError> {
        if self.failed {
            return Err(error(
                self.ordinal,
                "failed",
                "prior replay divergence is terminal",
            ));
        }
        let result = self.apply_checked(row);
        self.failed = result.is_err();
        result
    }
    fn apply_checked(
        &mut self,
        row: &ObservationRecord,
    ) -> Result<LiquidationWindowView, LiquidationReplayError> {
        let ctx = row.liquidation.as_deref().copied().ok_or_else(|| {
            error(
                self.ordinal.saturating_add(1),
                "context",
                "missing liquidation context",
            )
        })?;
        let n = ctx.ordinal;
        if !crate::observation::record::record_is_semantically_valid(row) {
            return Err(error(n, "record", "malformed liquidation record"));
        }
        if self.ordinal.checked_add(1) != Some(n) {
            return Err(error(
                n,
                "ordinal",
                "missing cold prefix, gap or duplicate assessment",
            ));
        }
        let source = row.observation.header.sample.source;
        if source.settings_revision != self.settings.revision()
            || source.settings_fingerprint != self.settings.fingerprint()
            || source.pair.as_str() != self.settings.pair().as_str()
        {
            return Err(error(n, "settings", "foreign Settings or pair"));
        }
        let raw = matches!(
            row.observation.payload,
            ObservationPayload::ForcedLiquidation { .. }
                | ObservationPayload::ForcedLiquidationDetails(_)
        );
        if raw && source.source_generation < self.generation {
            if ctx.pre_input_assessed_at_us != self.reducer.view().assessed_at_us
                || Some(ctx.refresh_at_us) != self.last_refresh
                || Some(ctx.quality) != self.last_quality
                || ctx.owner_generation != self.generation
            {
                return Err(error(
                    n,
                    "retired_raw",
                    "retired raw must preserve cached clocks and quality",
                ));
            }
            return self.finish(ctx, self.latest);
        }
        if !self.reducer.advance(ctx.pre_input_assessed_at_us) {
            return Err(error(
                n,
                "pre_input_assessment",
                "unexplained clock regression before input",
            ));
        }
        if raw {
            if source.source_generation > self.generation {
                self.reset(source.source_generation);
            }
            match row.observation.payload {
                ObservationPayload::ForcedLiquidationDetails(d) => {
                    if matches!(
                        self.reducer.apply(d, row.observation.header),
                        LiquidationApplyOutcome::RejectedInvalid
                            | LiquidationApplyOutcome::RejectedIdentity
                            | LiquidationApplyOutcome::RejectedOrder
                    ) {
                        self.invalid_at_us = ctx.refresh_at_us;
                    }
                }
                _ => {
                    self.missing_at_us = self
                        .missing_at_us
                        .max(row.observation.header.sample.receive_time_us)
                }
            }
        }
        let view = quality::refresh(self, ctx)?;
        if ctx.owner_generation != self.generation {
            return Err(error(
                n,
                "owner_generation",
                "saved generation disagrees with input/loss transitions",
            ));
        }
        self.last_refresh = Some(ctx.refresh_at_us);
        self.last_quality = Some(ctx.quality);
        self.finish(ctx, view)
    }
    fn finish(
        &mut self,
        ctx: LiquidationRecordContext,
        view: LiquidationWindowView,
    ) -> Result<LiquidationWindowView, LiquidationReplayError> {
        if let Some(field) = compare::first_difference(view, ctx.result) {
            return Err(error(
                ctx.ordinal,
                field,
                "saved liquidation result diverges from reconstructed inputs",
            ));
        }
        self.latest = view;
        self.ordinal = ctx.ordinal;
        Ok(view)
    }
    fn reset(&mut self, generation: u64) {
        self.reducer.reset();
        self.generation = generation;
        self.missing_at_us = 0;
        self.invalid_at_us = 0;
    }
}

/// Verify a complete cold contextual prefix in local processing-ordinal order.
/// Legacy-only raw captures return None; no unrecorded assessment is extrapolated.
pub fn replay_liquidation_records(
    records: &[ObservationRecord],
    settings: &SharedSettingsSnapshot,
) -> Result<Option<LiquidationWindowView>, LiquidationReplayError> {
    replay_liquidation_records_located(records, settings).map_err(|e| e.error)
}

fn replay_liquidation_records_inner(
    records: &[ObservationRecord],
    settings: &SharedSettingsSnapshot,
    origin: &mut Option<Origin>,
) -> Result<Option<LiquidationWindowView>, LiquidationReplayError> {
    for (physical_index, row) in records.iter().enumerate().filter(|(_, r)| {
        r.observation.header.family == ObservationFamily::ForcedLiquidation
            || r.observation.payload.family() == ObservationFamily::ForcedLiquidation
            || r.liquidation.is_some()
    }) {
        *origin = Some(Origin::Record(physical_index));
        if !crate::observation::record::record_is_semantically_valid(row) {
            return Err(error(0, "record", "malformed liquidation record"));
        }
    }
    if !records.iter().any(|r| r.liquidation.is_some()) {
        return Ok(None);
    }
    let mut ordered = records
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            r.observation.header.family == ObservationFamily::ForcedLiquidation
                || r.liquidation.is_some()
        })
        .collect::<Vec<_>>();
    if let Some((physical_index, _)) = ordered.iter().find(|(_, r)| r.liquidation.is_none()) {
        *origin = Some(Origin::Record(*physical_index));
        return Err(error(
            0,
            "context",
            "contextual capture contains unsupported raw-only rows",
        ));
    }
    ordered.sort_by_key(|(_, r)| r.liquidation.as_ref().expect("checked context").ordinal);
    *origin = None;
    let mut owner = LiquidationReplay::new(settings)?;
    let mut latest = None;
    for (physical_index, row) in ordered {
        *origin = Some(Origin::Record(physical_index));
        latest = Some(owner.apply(row)?);
    }
    Ok(latest)
}

#[cfg(test)]
#[path = "replay_controls_spec.rs"]
mod controls_spec;
#[cfg(test)]
#[path = "replay_spec.rs"]
mod spec;

pub(crate) fn replay_liquidation_records_located(
    records: &[ObservationRecord],
    settings: &SharedSettingsSnapshot,
) -> Result<
    Option<LiquidationWindowView>,
    crate::observation::replay_origin::LocatedReplayError<LiquidationReplayError>,
> {
    locate(|origin| replay_liquidation_records_inner(records, settings, origin))
}
