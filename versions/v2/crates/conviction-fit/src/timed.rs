//! A lane whose positions wait for their own plan instead of the next
//! signal. RESEARCH ONLY.
//!
//! Definition: at the open, with `s` the volatility over the barrier
//! horizon `H` (`ActivityReading::sigma_bps`), a plan of `span` gives the
//! position the width `w = s sqrt(span / H)` bps: it closes at `-w`, at
//! `+w` when `target` is set, and once `span` has passed. Between, the
//! signal neither closes nor resizes it.
//! Source: the triple barrier of Lopez de Prado (2018), "Advances in
//! Financial Machine Learning", ch. 3, with volatility barriers.
//! Hypothesis (operator, 2026-12-15): a position that knows how long its
//! target takes is not closed by the noise of the next seconds.
//! Validation: the active replay on days the weights did not see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timed {
    pub span_us: u64,
    pub target: bool,
}

/// The plan of an open position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Due {
    pub at_us: u64,
    pub width_bps: f64,
}

impl Timed {
    /// A short name for the report.
    #[must_use]
    pub fn name(self) -> String {
        format!(
            " + plan {} min{}",
            self.span_us / 60_000_000,
            if self.target { " with target" } else { "" }
        )
    }

    /// The plan of a position opened at `at_us`.
    #[must_use]
    pub fn due(self, at_us: u64, sigma_bps: f64, horizon_us: u64) -> Due {
        Due {
            at_us: at_us + self.span_us,
            width_bps: sigma_bps * (self.span_us as f64 / horizon_us as f64).sqrt(),
        }
    }

    /// Why a position `gross_bps` ahead closes now, if it does.
    #[must_use]
    pub fn ends(self, due: Due, at_us: u64, gross_bps: f64) -> Option<&'static str> {
        if gross_bps <= -due.width_bps {
            Some("stop")
        } else if self.target && gross_bps >= due.width_bps {
            Some("target")
        } else {
            (at_us >= due.at_us).then_some("time")
        }
    }
}

#[cfg(test)]
mod spec {
    use super::Timed;

    #[test]
    fn a_plan_closes_on_its_barriers_or_its_time() {
        let plan = Timed {
            span_us: 2_400,
            target: true,
        };
        let due = plan.due(100, 20.0, 600);
        assert_eq!((due.at_us, due.width_bps), (2_500, 40.0));
        assert_eq!(plan.ends(due, 200, 39.0), None);
        assert_eq!(plan.ends(due, 200, 40.0), Some("target"));
        assert_eq!(plan.ends(due, 200, -40.0), Some("stop"));
        assert_eq!(plan.ends(due, 2_500, 1.0), Some("time"));
        let open = Timed {
            target: false,
            ..plan
        };
        assert_eq!(open.ends(due, 200, 90.0), None);
    }
}
