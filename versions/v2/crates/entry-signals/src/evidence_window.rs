//! The span of history a piece observed, and the role that span allows.
use v2_operation_settings::LadderSettings;

use super::{EvidenceDescriptor, HorizonRole};

impl EvidenceDescriptor {
    /// The same piece, declared to have observed `window_us` of history.
    #[must_use]
    pub const fn observing(mut self, window_us: u64) -> Self {
        self.window_us = window_us;
        self
    }

    #[must_use]
    pub const fn window_us(&self) -> u64 {
        self.window_us
    }

    #[must_use]
    pub const fn role(&self) -> HorizonRole {
        self.role
    }

    /// The same piece with the role a measurement defined over
    /// `nominal_us` may carry on `ladder`.
    pub(crate) fn on_ladder(mut self, nominal_us: u64, ladder: &LadderSettings) -> Self {
        let floor_us = match self.role {
            HorizonRole::Thesis => ladder.thesis_us,
            HorizonRole::Context => ladder.context_us()[0],
            HorizonRole::Risk | HorizonRole::Timing => return self,
        };
        if nominal_us < floor_us {
            self.role = if nominal_us >= ladder.risk_us()[0] {
                HorizonRole::Risk
            } else {
                HorizonRole::Timing
            };
        }
        self
    }
}
