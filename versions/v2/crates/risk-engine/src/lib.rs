//! V2-7 Risk engine: pure rules over immutable inputs. No I/O, no clock, no
//! analysis, no venue. Disabled by default: nothing in the runtime calls it
//! until the composition slice wires a bounded lane.
mod aggregate;
mod entry_context;
mod entry_rules;
mod lane;
mod limit_ledger;
mod protection;
mod protection_book;
mod tier0;
mod tier1;

pub use aggregate::assess_entry;
pub use entry_context::EntryRiskContext;
pub use entry_rules::evaluate_rule;
pub use lane::{LaneMetrics, LaneOutcome, RiskLane};
pub use limit_ledger::{LimitLedger, ResetRefused};
pub use protection::{IllegalTransition, is_confirmed_for, transition};
pub use protection_book::{ProtectionBook, ProtectionCommand};
pub use tier0::{LiquidationResponse, Tier0Input, Tier0Policy, assess_tier0};
pub use tier1::{
    Advantage, ExtensionPolicy, Tier1Input, Tier1Policy, Tier1State, Tier1Validity, assess_tier1,
};

#[path = "entry_rules_spec.rs"]
mod entry_rules_spec;
#[path = "entry_support.rs"]
mod entry_support;
#[path = "lane_spec.rs"]
mod lane_spec;
#[path = "limit_ledger_spec.rs"]
mod limit_ledger_spec;
#[path = "protection_book_spec.rs"]
mod protection_book_spec;
#[path = "protection_spec.rs"]
mod protection_spec;
#[path = "shadow_double_spec.rs"]
mod shadow_double_spec;
#[path = "tier0_spec.rs"]
mod tier0_spec;
#[path = "tier1_spec.rs"]
mod tier1_spec;
