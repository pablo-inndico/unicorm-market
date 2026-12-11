//! The slow rungs of the horizon ladder and the names of the pieces the
//! host instantiates on each of them.
//!
//! A piece that reads a window is built once per rung from a measurement
//! taken over that rung's window, so the thesis and each context horizon
//! receive votes from several families. The names are fixed text because
//! an evidence name is `&'static str`.
use v2_entry_signals::HorizonRole;
use v2_operation_settings::LadderSettings;

/// The names of the six window-parametrised pieces on one rung.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RungNames {
    pub trend: &'static str,
    pub cvd: &'static str,
    pub flow_persistence: &'static str,
    pub oi_delta_regime: &'static str,
    pub liquidation_pressure: &'static str,
    pub spot_lead: &'static str,
}

/// One slow rung: its role in the fusion and its window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rung {
    pub role: HorizonRole,
    pub window_us: u64,
    pub names: RungNames,
}

macro_rules! names {
    ($rung:literal) => {
        RungNames {
            trend: concat!("trend@", $rung),
            cvd: concat!("cvd@", $rung),
            flow_persistence: concat!("flow_persistence@", $rung),
            oi_delta_regime: concat!("oi_delta_regime@", $rung),
            liquidation_pressure: concat!("liquidation_pressure@", $rung),
            spot_lead: concat!("spot_lead@", $rung),
        }
    };
}

/// Thesis, then the three context rungs, shortest first.
#[must_use]
pub fn rungs(ladder: &LadderSettings) -> [Rung; 4] {
    let [short, mid, long] = ladder.context_us();
    let rung = |role, window_us, names| Rung {
        role,
        window_us,
        names,
    };
    [
        rung(HorizonRole::Thesis, ladder.thesis_us, names!("thesis")),
        rung(HorizonRole::Context, short, names!("context_short")),
        rung(HorizonRole::Context, mid, names!("context_mid")),
        rung(HorizonRole::Context, long, names!("context_long")),
    ]
}
