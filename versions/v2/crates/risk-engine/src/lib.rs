//! V2-7 Risk engine: pure rules over immutable inputs. No I/O, no clock, no
//! analysis, no venue. Disabled by default: nothing in the runtime calls it
//! until the composition slice wires a bounded lane.
mod protection;
mod tier0;

pub use protection::{IllegalTransition, is_confirmed_for, transition};
pub use tier0::{LiquidationResponse, Tier0Input, Tier0Policy, assess_tier0};

#[path = "protection_spec.rs"]
mod protection_spec;
#[path = "tier0_spec.rs"]
mod tier0_spec;
