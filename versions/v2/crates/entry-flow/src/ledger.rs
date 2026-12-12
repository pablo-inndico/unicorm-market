//! The limit ledger of the simulated session across restarts.
//!
//! The daily and weekly breakers count closed positions. A process that
//! forgot them on restart would reset a tripped breaker, so the closes of
//! the chain are kept and replayed into the ledger at start. A ledger
//! that cannot be trusted (written under other settings, or corrupt) is
//! not replaced by an empty one: the session starts with its ledger
//! unrestored, which keeps both breakers blocking, and says why.
use v2_operation_settings::OperationSnapshot;
use v2_risk_engine::LimitLedger;
use v2_risk_simulation::{ExitReason, HoldPolicy, Session, TradeReport};
use v2_runtime_core::{DurationMicros, QuoteAmount, UnixMicros, seconds_to_micros};

use crate::session_terms;

/// History the ledger needs: the current week and the day before it.
pub const LEDGER_WINDOW_US: DurationMicros = 8 * 86_400_000_000;

/// One closed position as the breakers count it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LedgerClose {
    pub closed_at_us: UnixMicros,
    /// Realized result net of every cost.
    pub net_quote: QuoteAmount,
    pub by_stop: bool,
}

impl LedgerClose {
    #[must_use]
    pub fn of(report: &TradeReport) -> Self {
        Self {
            closed_at_us: report.closed_at_us,
            net_quote: report.net_quote,
            by_stop: report.exit == ExitReason::VenueStop,
        }
    }
}

/// Why a kept ledger is not replayed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LedgerRejection {
    /// Written under settings with another fingerprint.
    ForeignSettings,
    /// A row does not match its checksum or cannot be read.
    Corrupt,
}

impl std::fmt::Display for LedgerRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ForeignSettings => "limit ledger written under other settings",
            Self::Corrupt => "limit ledger corrupt",
        })
    }
}

/// What the store knows of the ledger when the process starts.
#[derive(Clone, Debug, PartialEq)]
pub enum LedgerStart {
    /// Every close inside the ledger window, oldest first; empty on a
    /// first start.
    Restored(Vec<LedgerClose>),
    Rejected(LedgerRejection),
}

impl LedgerStart {
    /// The ledger of a first start: nothing closed yet.
    #[must_use]
    pub const fn fresh() -> Self {
        Self::Restored(Vec::new())
    }
}

/// How positions are held under `settings`: one source for the horizon,
/// the one the barriers and the virtual paths use.
#[must_use]
pub fn hold_policy(settings: &OperationSnapshot) -> HoldPolicy {
    let horizon = seconds_to_micros(settings.barriers.horizon_secs);
    HoldPolicy {
        horizon_us: horizon.unwrap_or(HoldPolicy::REFERENCE.horizon_us),
        confirmation_deadline_us: settings.execution.protection_confirmation_us,
    }
}

/// The session of the chain at `now_us` with its ledger as `ledger` says.
#[must_use]
pub fn session(settings: &OperationSnapshot, now_us: UnixMicros, ledger: &LedgerStart) -> Session {
    let terms = session_terms(&settings.execution);
    let mut session = Session::new(terms, now_us.saturating_sub(LEDGER_WINDOW_US));
    session.hold = hold_policy(settings);
    match ledger {
        LedgerStart::Restored(closes) => {
            let breakers = session.breakers;
            for close in closes {
                let (at_us, net) = (close.closed_at_us, close.net_quote);
                session
                    .ledger
                    .record_close(at_us, net, close.by_stop, &breakers);
            }
        }
        LedgerStart::Rejected(_) => {
            let margin = terms.capital_quote * terms.exposure_fraction;
            session.ledger = LimitLedger::unrestored(margin, now_us);
        }
    }
    session.now_us = now_us;
    session
}
