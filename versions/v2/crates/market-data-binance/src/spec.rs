include!("lib_spec.rs");

#[path = "rpi_depth_spec.rs"]
mod rpi_depth;

#[path = "reference_sampler_spec.rs"]
mod reference_sampler;

#[path = "reference_sampler_live_spec.rs"]
mod reference_sampler_live;

#[path = "open_interest_history_spec.rs"]
mod open_interest_history;

#[path = "open_interest_history_live_spec.rs"]
mod open_interest_history_live;
