//! Provider positioning adapters; populations are never interchangeable.
pub use crate::sampled_worker::{
    Credential as MarketDataCredential, CredentialError as MarketDataCredentialError,
};
mod global_contract;
mod global_delivery;
mod global_parser;
mod global_worker;
mod top_account_contract;
mod top_account_delivery;
mod top_account_parser;
mod top_account_worker;

pub use global_contract::{
    GLOBAL_ACCOUNT_PERIOD_US, GlobalAccountRatioError, GlobalAccountRatioRequest,
    GlobalAccountRatioResponse, GlobalAccountRatioSample,
};
pub use global_delivery::{
    GlobalAccountCustodyError, GlobalAccountOutputRefusal, GlobalAccountRequestAdmission,
    GlobalAccountRequestCustody, GlobalAccountRequestFailure, global_response_request,
};
pub use global_parser::parse_global_account_ratio_response;
pub use global_worker::{GlobalAccountRatioSampler, GlobalAccountRatioSamplerConfig};
pub use top_account_contract::{
    TOP_TRADER_ACCOUNT_PERIOD_US, TOP_TRADER_ACCOUNT_ROUTE, TopTraderAccountAccess,
    TopTraderAccountPopulation, TopTraderAccountRatioError, TopTraderAccountRatioRequest,
    TopTraderAccountRatioResponse, TopTraderAccountRatioSample,
};
pub use top_account_delivery::{
    TopTraderAccountCustodyError, TopTraderAccountOutputRefusal, TopTraderAccountRequestAdmission,
    TopTraderAccountRequestCustody, TopTraderAccountRequestFailure, top_account_response_request,
};
pub use top_account_parser::parse_top_trader_account_ratio_response;
pub use top_account_worker::{TopTraderAccountRatioSampler, TopTraderAccountRatioSamplerConfig};

#[cfg(test)]
mod global_spec;
#[cfg(test)]
mod top_account_spec;

mod top_position_contract;
mod top_position_parser;
pub use top_position_contract::{
    TOP_TRADER_POSITION_PERIOD_US, TOP_TRADER_POSITION_ROUTE, TopTraderPositionAccess,
    TopTraderPositionPopulation, TopTraderPositionRatioError, TopTraderPositionRatioRequest,
    TopTraderPositionRatioResponse, TopTraderPositionRatioSample,
};
pub use top_position_parser::parse_top_trader_position_ratio_response;
#[cfg(test)]
mod top_position_spec;

mod top_position_delivery;
mod top_position_worker;
pub use top_position_delivery::{
    TopTraderPositionCustodyError, TopTraderPositionOutputRefusal,
    TopTraderPositionRequestAdmission, TopTraderPositionRequestCustody,
    TopTraderPositionRequestFailure, top_position_response_request,
};
pub use top_position_worker::{TopTraderPositionRatioSampler, TopTraderPositionRatioSamplerConfig};
