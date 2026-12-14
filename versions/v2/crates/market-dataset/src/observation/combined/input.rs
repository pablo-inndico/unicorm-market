use super::{SemanticReplayRequest, outcome::error, rpi};
use crate::{
    SegmentManifest,
    observation::{
        BaseCaptureRunId, CausalReplayItem, HistoricalReplayAudit, ObservationFamilyCapture,
        ObservationRecorderSet, ObservationReplayError, read_observation_family,
        replay::assessment,
        rpi_depth::{RpiDepthCapture, read_rpi_depth_capture},
    },
};
use std::{fs, path::Path};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) struct Inputs {
    pub base_disposition: super::BaseReplayDisposition,
    pub id: BaseCaptureRunId,
    pub items: Vec<CausalReplayItem>,
    pub captures: Vec<(ObservationFamily, ObservationFamilyCapture)>,
    pub rpi_capture: RpiDepthCapture,
    pub oi_recorded_order: Vec<(ObservationFamily, Vec<usize>)>,
}

impl Inputs {
    pub fn capture(&self, family: ObservationFamily) -> &ObservationFamilyCapture {
        &self
            .captures
            .iter()
            .find(|(f, _)| *f == family)
            .expect("closed registry loaded")
            .1
    }
    pub fn has_loss(&self, family: ObservationFamily) -> bool {
        let data = self.capture(family);
        !data.losses.is_empty() || data.lineage_overflow != 0
    }
    pub fn historical_audit(&self) -> HistoricalReplayAudit {
        let data = self.capture(ObservationFamily::HistoricalOpenInterest);
        HistoricalReplayAudit {
            dispositions: data.historical_dispositions.clone(),
            duplicate_overflow: data.duplicate_disposition_overflow,
            changed_tuple_overflow: data.changed_tuple_disposition_overflow,
            temporal_regression_overflow: data.temporal_regression_disposition_overflow,
            settings_mismatch_overflow: data.settings_mismatch_disposition_overflow,
            losses: data.losses.clone(),
            lineage_overflow: data.lineage_overflow,
        }
    }
}

pub(super) fn load(
    base_run: &Path,
    root: &Path,
    settings: &SharedSettingsSnapshot,
) -> Result<Inputs, ObservationReplayError> {
    let (id, base, base_disposition) = super::base_compatibility::read(base_run, settings)?;
    if base_disposition == super::BaseReplayDisposition::VerifiedSchema3 {
        verify_base_settings(base_run, settings)?;
    }
    let mut items = base
        .into_iter()
        .map(CausalReplayItem::Base)
        .collect::<Vec<_>>();
    let mut captures = Vec::with_capacity(ObservationFamily::ALL.len());
    let mut oi_recorded_order = Vec::with_capacity(2);
    for family in ObservationFamily::ALL {
        let reader = if matches!(
            family,
            ObservationFamily::CurrentOpenInterest | ObservationFamily::HistoricalOpenInterest
        ) {
            crate::observation::reader::read_observation_family_recorded
        } else {
            read_observation_family
        };
        let mut data = reader(
            root,
            &id,
            settings.revision(),
            settings.fingerprint(),
            family,
        )
        .map_err(|reason| error(format!("observation/family-{:02}", family.code()), reason))?;
        if data.incomplete.is_some() {
            return Err(error(
                ObservationRecorderSet::family_root(
                    root,
                    settings.revision(),
                    settings.fingerprint(),
                    &id,
                    family,
                )
                .join("INCOMPLETE.json")
                .display()
                .to_string(),
                "incomplete observation family capture",
            ));
        }
        if matches!(
            family,
            ObservationFamily::CurrentOpenInterest | ObservationFamily::HistoricalOpenInterest
        ) {
            oi_recorded_order.push((family, public_order(&mut data)));
        }
        items.extend(
            data.records
                .iter()
                .cloned()
                .map(CausalReplayItem::Observation),
        );
        items.extend(
            data.losses
                .iter()
                .cloned()
                .map(|lineage| CausalReplayItem::ObservationLoss { family, lineage }),
        );
        captures.push((family, data));
    }
    items.sort_by_key(CausalReplayItem::order);
    let rpi_capture =
        read_rpi_depth_capture(root, &id, settings.revision(), settings.fingerprint())
            .map_err(|reason| error("rpi-depth/reader", reason))?;
    Ok(Inputs {
        base_disposition,
        id,
        items,
        captures,
        rpi_capture,
        oi_recorded_order,
    })
}

fn verify_base_settings(
    run: &Path,
    settings: &SharedSettingsSnapshot,
) -> Result<(), ObservationReplayError> {
    for entry in fs::read_dir(run).map_err(|e| error("base/settings", e.to_string()))? {
        let path = entry
            .map_err(|e| error("base/settings", e.to_string()))?
            .path();
        if !path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().ends_with(".manifest.json"))
        {
            continue;
        }
        let manifest: SegmentManifest = serde_json::from_slice(
            &fs::read(&path).map_err(|e| error(path.display().to_string(), e.to_string()))?,
        )
        .map_err(|e| error(path.display().to_string(), e.to_string()))?;
        if (manifest.settings_revision, manifest.settings_fingerprint)
            != (settings.revision(), settings.fingerprint())
        {
            return Err(error(
                path.display().to_string(),
                "base capture Settings differ from complete replay Settings",
            ));
        }
    }
    Ok(())
}

pub(super) fn assess(
    inputs: &Inputs,
    request: &SemanticReplayRequest,
) -> Result<u64, ObservationReplayError> {
    let audit = inputs.historical_audit();
    let overflow = inputs
        .captures
        .iter()
        .filter(|(f, _)| *f != ObservationFamily::HistoricalOpenInterest)
        .map(|(f, data)| (*f, data.lineage_overflow))
        .collect::<Vec<_>>();
    let mut end = assessment::resolve(&inputs.items, &audit, &overflow, None)?
        .max(rpi::last_available(&inputs.rpi_capture));
    let publications = publication_times(request);
    end = end.max(
        publications
            .iter()
            .map(|(time, _, _)| *time)
            .max()
            .unwrap_or(0),
    );
    if let Some(cut) = request.assessed_at_us {
        let mut future = assessment::first_future(&inputs.items, &audit, cut);
        if let Some(candidate) = rpi::first_future(&inputs.rpi_capture, cut) {
            if future
                .as_ref()
                .is_none_or(|current| candidate.0 < current.0)
            {
                future = Some(candidate);
            }
        }
        for (time, family, path) in publications.into_iter().filter(|(time, _, _)| *time > cut) {
            let key = (time, 0, family.code(), 4, 0, (0, 0));
            if future.as_ref().is_none_or(|current| key < current.0) {
                future = Some((
                    key,
                    error(path, "observed publication is after replay assessment time"),
                ));
            }
        }
        if let Some((_, error)) = future {
            return Err(error);
        }
        rpi::check_untimed(&inputs.rpi_capture)?;
        assessment::resolve(&inputs.items, &audit, &overflow, Some(cut))?;
        // Reuse the historical assessment gate without reducing market rows.
        crate::observation::replay_open_interest_records_with_audit_at(&[], audit, cut)
            .map_err(|e| error(e.first_divergent_input, e.reason))?;
        Ok(cut)
    } else {
        Ok(end)
    }
}

fn publication_times(
    request: &SemanticReplayRequest,
) -> Vec<(u64, ObservationFamily, &'static str)> {
    [
        request.market_publication.as_ref().map(|context| {
            (
                context.observed.published_at_us,
                ObservationFamily::ReferencePrice,
                "publication/market",
            )
        }),
        request.global_account.map(|c| {
            (
                c.published_at_us,
                ObservationFamily::GlobalAccountRatio,
                "publication/global-account",
            )
        }),
        request.top_account.as_ref().map(|c| {
            (
                c.published_at_us,
                ObservationFamily::TopTraderAccountRatio,
                "publication/top-account",
            )
        }),
        request.top_position.as_ref().map(|c| {
            (
                c.published_at_us,
                ObservationFamily::TopTraderPositionRatio,
                "publication/top-position",
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Preserve the old public row order and retain its inverse physical-file permutation.
fn public_order(data: &mut ObservationFamilyCapture) -> Vec<usize> {
    let mut indexed = data.records.drain(..).enumerate().collect::<Vec<_>>();
    indexed.sort_by_key(|(_, row)| crate::observation::reader::record_order(row));
    let mut permutation = vec![0; indexed.len()];
    for (public_index, (physical_index, row)) in indexed.into_iter().enumerate() {
        permutation[physical_index] = public_index;
        data.records.push(row);
    }
    permutation
}
