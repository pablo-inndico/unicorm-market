//! Dataset-only historical open-interest source with bounded batch loss accounting.

mod contract;
mod envelope;
mod parser;
mod projection;
mod worker;

pub use contract::{
    HistoricalOpenInterestBatch, HistoricalOpenInterestRequest, HistoricalOpenInterestRow,
    ProviderReportedOpenInterestValue,
};
#[cfg(test)]
pub(crate) use parser::charged_historical_row_bytes;
pub use parser::parse_historical_open_interest_response;
pub use worker::{
    HistoricalOpenInterestSampler, HistoricalOpenInterestSamplerConfig,
    HistoricalOpenInterestStatus,
};

#[cfg(test)]
pub(crate) use worker::{
    HistoricalRequestProjection, HistoricalRequestProjectionAuthority, batch_loss_envelope_for_test,
};

#[cfg(test)]
mod queue_spec;
