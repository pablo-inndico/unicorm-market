//! The execution port: where a decision becomes an opened or closed
//! position. `shadow` simulates locally; `real` is declared and refuses.
use v2_risk_simulation::{
    Admission, EntryView, Fault, OpenState, OpenTrade, Opening, Session, Tick, TradeReport,
};

mod offer;
pub use offer::Answer;
pub use v2_risk_simulation::{Offer, PreparedOffer};

/// Why the port did not do what it was asked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionError {
    /// Real execution is not implemented and cannot be enabled here.
    RealExecutionDisabled,
    PositionAlreadyOpen,
    /// The plan of the candidate could not be built; nothing was opened.
    PlanNotBuilt,
    /// The economic owner could not price the candidate.
    PlanUnavailable(v2_risk_contracts::PlanBuildError),
    /// The validated routes do not define a finite reward per positive stop loss.
    RewardRiskUnavailable,
    /// A persisted position could not be resumed.
    NotRecovered,
    /// The store refused the open position; the port still holds it.
    NotPersisted(&'static str),
}

/// What happened to a candidate offered to the port.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OpenOutcome {
    Opened,
    /// Risk vetoed it; the report says which rule.
    NotOpened(TradeReport),
}

/// Where an open position is kept across a stop of the process.
pub trait PositionStore {
    fn save(&mut self, state: &OpenState) -> Result<(), &'static str>;
}

/// Opening, observing and shutting down, the same in every mode.
pub trait ExecutionPort {
    fn open(
        &mut self,
        name: &'static str,
        view: &EntryView<'_>,
    ) -> Result<OpenOutcome, ExecutionError>;
    /// Opens `offer` under its own policy and terms, unless Risk vetoes it.
    fn open_under(&mut self, offer: &Offer<'_>) -> Result<Answer, ExecutionError>;
    /// Admits an already priced offer. Existing adapters can handle its original request.
    fn open_prepared(&mut self, offer: &PreparedOffer<'_>) -> Result<Answer, ExecutionError> {
        self.open_under(offer.offer())
    }
    /// One market observation; a report when the position closed on it.
    fn observe(&mut self, tick: &Tick) -> Result<Option<TradeReport>, ExecutionError>;
    /// Persists the open position, if any, before the process stops.
    fn shut_down(&mut self, store: &mut dyn PositionStore) -> Result<(), ExecutionError>;
    fn has_open_position(&self) -> bool;
    /// The open position as it would be persisted, if any.
    fn open_position(&self) -> Option<OpenState>;
}

/// Local simulation of opening and closing. It adds no cost math of its
/// own: plan, Risk verdict, protection, fees, spread and impact are those
/// of `risk-simulation` and `execution-economics`, in their units.
pub struct ShadowExecution {
    session: Session,
    open: Option<Box<OpenTrade>>,
}

impl ShadowExecution {
    #[must_use]
    pub fn new(session: Session) -> Self {
        Self {
            session,
            open: None,
        }
    }
    /// A port that continues a persisted position.
    pub fn resume(
        mut session: Session,
        name: &'static str,
        state: &OpenState,
    ) -> Result<Self, ExecutionError> {
        let trade = OpenTrade::recover(&mut session, name, state)
            .map_err(|_| ExecutionError::NotRecovered)?;
        Ok(Self {
            session,
            open: Some(trade),
        })
    }
}

impl ExecutionPort for ShadowExecution {
    fn open(
        &mut self,
        name: &'static str,
        view: &EntryView<'_>,
    ) -> Result<OpenOutcome, ExecutionError> {
        if self.open.is_some() {
            return Err(ExecutionError::PositionAlreadyOpen);
        }
        match OpenTrade::open(&mut self.session, name, Fault::None, view) {
            Ok(Opening::Opened(trade)) => {
                self.open = Some(trade);
                Ok(OpenOutcome::Opened)
            }
            Ok(Opening::NotOpened(report)) => Ok(OpenOutcome::NotOpened(report)),
            Err(_) => Err(ExecutionError::PlanNotBuilt),
        }
    }
    fn open_under(&mut self, offer: &Offer<'_>) -> Result<Answer, ExecutionError> {
        if self.open.is_some() {
            return Err(ExecutionError::PositionAlreadyOpen);
        }
        let prepared = offer.prepare().map_err(|_| ExecutionError::PlanNotBuilt)?;
        self.open_prepared(&prepared)
    }
    fn open_prepared(&mut self, offer: &PreparedOffer<'_>) -> Result<Answer, ExecutionError> {
        if self.open.is_some() {
            return Err(ExecutionError::PositionAlreadyOpen);
        }
        match offer
            .admit(&mut self.session)
            .map_err(|_| ExecutionError::PlanNotBuilt)?
        {
            Admission::Opened(trade) => {
                self.open = Some(trade);
                Ok(Answer::Opened)
            }
            Admission::Vetoed(rules) => Ok(Answer::Vetoed(rules)),
        }
    }
    fn observe(&mut self, tick: &Tick) -> Result<Option<TradeReport>, ExecutionError> {
        let Some(trade) = self.open.as_mut() else {
            return Ok(None);
        };
        let report = trade.step(&mut self.session, tick);
        if report.is_some() {
            self.open = None;
        }
        Ok(report)
    }
    fn shut_down(&mut self, store: &mut dyn PositionStore) -> Result<(), ExecutionError> {
        let Some(trade) = self.open.as_ref() else {
            return Ok(());
        };
        store
            .save(&trade.state())
            .map_err(ExecutionError::NotPersisted)?;
        self.open = None;
        Ok(())
    }
    fn has_open_position(&self) -> bool {
        self.open.is_some()
    }
    fn open_position(&self) -> Option<OpenState> {
        self.open.as_ref().map(|trade| trade.state())
    }
}

/// Real execution: declared so the seam exists, and nothing else. It holds
/// no endpoint, credential or order code, and every call is refused.
pub struct RealExecution;

impl ExecutionPort for RealExecution {
    fn open(
        &mut self,
        _name: &'static str,
        _view: &EntryView<'_>,
    ) -> Result<OpenOutcome, ExecutionError> {
        Err(ExecutionError::RealExecutionDisabled)
    }
    fn open_under(&mut self, _offer: &Offer<'_>) -> Result<Answer, ExecutionError> {
        Err(ExecutionError::RealExecutionDisabled)
    }
    fn observe(&mut self, _tick: &Tick) -> Result<Option<TradeReport>, ExecutionError> {
        Err(ExecutionError::RealExecutionDisabled)
    }
    fn shut_down(&mut self, _store: &mut dyn PositionStore) -> Result<(), ExecutionError> {
        Err(ExecutionError::RealExecutionDisabled)
    }
    fn has_open_position(&self) -> bool {
        false
    }
    fn open_position(&self) -> Option<OpenState> {
        None
    }
}

#[path = "offer_spec.rs"]
mod offer_spec;
#[path = "port_spec.rs"]
mod port_spec;
