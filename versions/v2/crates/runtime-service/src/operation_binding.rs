//! Binding of the operation settings at the composition root.
//!
//! The operation settings are optional here: without the file named by
//! `V2_OPERATION_SETTINGS_PATH` nothing is installed, the adapters keep
//! their route idle bound only and no direction owner exists. With it, the
//! accepted, immutable snapshot is installed once for the process and the
//! `intake` section becomes the per-stream silence limits of the adapters.
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use v2_market_data_binance::{SpotSilenceLimits, StreamSilenceLimits};

mod measuring;
use measuring::{MeasureKeep, Paths, start_measuring};

use crate::evidence_pipeline::EvidencePipeline;
use v2_operation_settings::{IntakeSettings, OperationCandidate, OperationSnapshot};

static INSTALLED: OnceLock<Arc<OperationSnapshot>> = OnceLock::new();

/// The per-stream silence limits of `intake`; none when it is absent.
/// Settings hold microseconds and the adapter takes a `Duration`: this is
/// the one place that crosses. Liquidations stay unwatched because the
/// venue may legitimately publish none.
pub(crate) fn stream_silence(intake: Option<&IntakeSettings>) -> StreamSilenceLimits {
    let Some(intake) = intake else {
        return StreamSilenceLimits::NONE;
    };
    StreamSilenceLimits {
        depth: Some(Duration::from_micros(intake.depth_silence_us)),
        trades: intake.trades_silence().map(Duration::from_micros),
        mark_price: intake.mark_price_silence().map(Duration::from_micros),
        liquidations: None,
    }
}

/// The per-stream silence limits of the spot route: its book stream is
/// held to the depth limit of `intake` and its trades to the trades limit.
pub(crate) fn spot_silence(intake: Option<&IntakeSettings>) -> SpotSilenceLimits {
    let Some(intake) = intake else {
        return SpotSilenceLimits::NONE;
    };
    SpotSilenceLimits {
        book: Some(Duration::from_micros(intake.depth_silence_us)),
        trades: intake.trades_silence().map(Duration::from_micros),
    }
}

/// The spot silence limits of the installed settings; none before any.
pub(crate) fn installed_spot_silence() -> SpotSilenceLimits {
    spot_silence(INSTALLED.get().map(|snapshot| &snapshot.intake))
}

/// Reads, validates and seals the operation settings in `path`.
pub(crate) fn load(path: &Path) -> Result<Arc<OperationSnapshot>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("operation settings cannot be read: {error}"))?;
    let refused = |error| format!("operation settings refused: {error:?}");
    OperationCandidate::parse(&text)
        .map_err(refused)?
        .accept(1)
        .map_err(refused)
}

/// Installs `snapshot` for the process; the first installation wins.
pub(crate) fn install(snapshot: Arc<OperationSnapshot>) {
    let _ = INSTALLED.set(snapshot);
}

/// The silence limits of the installed settings; none when nothing was
/// installed.
pub(crate) fn installed_stream_silence() -> StreamSilenceLimits {
    stream_silence(INSTALLED.get().map(|snapshot| &snapshot.intake))
}

/// Starts the evidence pipeline for the process. MEASUREMENT ONLY: without
/// `V2_OPERATION_SETTINGS_PATH` nothing is installed, so there are no
/// stream silence limits and no direction owner; with it, the owner exists
/// only when the file sets `direction.mode = measure`.
pub(crate) fn start_evidence(capacity: usize) -> std::io::Result<(EvidencePipeline, MeasureKeep)> {
    let operation = std::env::var_os("V2_OPERATION_SETTINGS_PATH")
        .map(|path| load(Path::new(&path)))
        .transpose()
        .map_err(std::io::Error::other)?;
    let Some(snapshot) = operation else {
        let pipeline = EvidencePipeline::start_measuring(capacity, None);
        let keep = MeasureKeep {
            status: None,
            direction_log: None,
            flow: None,
        };
        return Ok((pipeline, keep));
    };
    install(Arc::clone(&snapshot));
    start_measuring(capacity, &snapshot, &Paths::from_env(), crate::now_us)
}

#[cfg(test)]
#[path = "operation_binding_spec.rs"]
mod spec;
