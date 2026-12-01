//! Schema1 lengths and accepted input custody, before allocating encoder output.
use super::super::{RpiDepthGenerationMetadata, RpiDepthRecord, validation::validate_record};
use v2_market_observation::{RpiDepthGridProvenance, RpiDepthObservation, SourceIdentity};
use v2_runtime_core::ExactBookLevel;

pub(in super::super) struct EncodingPlan {
    pub(in super::super) encoded_bytes: usize,
    pub(in super::super) input_bytes: usize,
}

pub(in super::super) fn encoding_plan(record: &RpiDepthRecord) -> Result<EncodingPlan, String> {
    validate_record(record)?;
    let mut input_bytes = 0;
    let encoded_bytes = match record {
        RpiDepthRecord::Observation(observation) => {
            let (identity, provenance, bids, asks, prefix, missing) = match observation {
                RpiDepthObservation::Snapshot(v) => (
                    v.identity,
                    v.grid_provenance,
                    &v.bids,
                    &v.asks,
                    76,
                    "new RPI snapshot requires grid provenance",
                ),
                RpiDepthObservation::Delta(v) => (
                    v.identity,
                    v.grid_provenance,
                    &v.bids,
                    &v.asks,
                    91,
                    "new RPI delta requires grid provenance",
                ),
            };
            let provenance = provenance.ok_or_else(|| missing.to_owned())?;
            input_bytes = bids
                .capacity()
                .checked_add(asks.capacity())
                .and_then(|n| n.checked_mul(std::mem::size_of::<ExactBookLevel>()))
                .ok_or_else(|| "RPI input capacity overflow".to_owned())?;
            prefix
                + identity_bytes(identity)
                + provenance_bytes(provenance)
                + 16 * (bids.len() + asks.len())
        }
        RpiDepthRecord::Generation(v) => {
            let RpiDepthGenerationMetadata::Exact { provenance, .. } = v.metadata else {
                return Err("new RPI generation requires exact grid provenance".to_owned());
            };
            41 + identity_bytes(v.identity) + provenance_bytes(provenance)
        }
        RpiDepthRecord::Loss(_) => 79,
        RpiDepthRecord::Quality(v) => {
            let count = v.quality.limitations.iter().count();
            if count != v.quality.limitations.len() {
                return Err("unknown RPI quality limitation bits".to_owned());
            }
            67 + identity_bytes(v.identity) + 2 * count
        }
    };
    Ok(EncodingPlan {
        encoded_bytes,
        input_bytes,
    })
}

// Fixed fields mirror the unchanged cursor/schema1 layout. PairIdentity is <=24 bytes.
fn identity_bytes(value: SourceIdentity) -> usize {
    33 + value.pair.as_str().len()
}
fn provenance_bytes(value: RpiDepthGridProvenance) -> usize {
    25 + value.symbol.as_str().len()
}
