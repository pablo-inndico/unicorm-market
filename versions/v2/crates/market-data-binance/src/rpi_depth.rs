//! Independent Binance USD-M RPI-inclusive depth source.

mod adapter;
mod connect;
mod contract;
mod deadline;
mod io_cancel;
mod metadata;
mod parser;
#[cfg(test)]
pub(crate) mod phase_probe;
mod rest_request;
mod stream;
mod tls;
mod worker;

pub use adapter::RpiDepthAdapter;
#[cfg(test)]
pub(crate) use adapter::{
    RPI_SOURCE_QUEUE_BYTE_CAPACITY, RpiDepthQueueError, bounded_payload_channel,
};
#[cfg(test)]
pub(crate) use connect::rpi_websocket_config;
pub use connect::{
    RpiSocketAbortRegistry, connect_preselected_websocket, connect_preselected_websocket_until,
    resolve_future_with_deadline, resolve_host,
};
pub use contract::{
    MAX_RPI_FRAME_BYTES, MAX_RPI_REST_BODY_BYTES, RpiDepthConfig, RpiDepthDelta, RpiDepthError,
    RpiDepthErrorCode, RpiDepthIdentity, RpiDepthParseContext, RpiDepthPayload, RpiDepthSnapshot,
    RpiDepthStatus, RpiGenerationAddresses, RpiRequestTelemetry, RpiRestRequestKind,
    RpiTransportPolicy, select_generation_address,
};
pub use metadata::{RpiDepthMetadata, RpiDepthMetadataEndpoint, RpiDepthMetadataFilter};
pub use parser::{parse_rpi_delta, parse_rpi_instrument_grid, parse_rpi_snapshot, rpi_stream_name};
pub use stream::RpiRestClient;
#[cfg(test)]
pub(crate) use stream::buffer_until_snapshot;
#[cfg(test)]
pub(crate) use stream::{RpiBootstrapBuffer, RpiBufferedFrame, delta_reaches_snapshot};
