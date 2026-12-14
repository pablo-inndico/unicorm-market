//! Loss qualification of ONLY declared selected dependencies; raw audit stays intact.
use super::super::{SemanticReplayLocation as Location, input::Inputs};
use super::{
    L,
    support::{Checked, diverged, unknown},
};
use crate::observation::{ObservationLossCause as Cause, RecordedInputKind as Kind};
use v2_market_observation::*;

#[derive(Clone, Copy)]
pub(super) struct Dependency {
    pub sample: ProviderSampleIdentity,
    pub kind: Kind,
}

fn family(id: ProviderSampleIdentity) -> ObservationFamily {
    match id.source.route {
        SourceRoute::MarkPrice => ObservationFamily::ReferencePrice,
        SourceRoute::CurrentOpenInterest => ObservationFamily::CurrentOpenInterest,
        _ => ObservationFamily::ExecutedTrade,
    }
}
fn same_namespace(a: SourceIdentity, b: SourceIdentity) -> bool {
    a.venue == b.venue
        && a.market_family == b.market_family
        && a.pair == b.pair
        && a.route == b.route
        && a.settings_revision == b.settings_revision
        && a.settings_fingerprint == b.settings_fingerprint
        && if matches!(
            a.route,
            SourceRoute::FuturesPublicTrade | SourceRoute::SpotPublicTrade
        ) {
            (a.provenance == IdentityProvenance::CompatibilityRoute)
                == (b.provenance == IdentityProvenance::CompatibilityRoute)
        } else {
            a.provenance == b.provenance
        }
}
/// Known recorder loss cannot revoke live authority; missing selected rows/prefix
/// are checked numerically. Known ingress loss must agree with the copied gate.
/// A point may recover after its boundary; trade loss retires that whole epoch.
pub(super) fn check(
    inputs: &Inputs,
    deps: &[Dependency],
    root: u64,
    gate_current: bool,
    trade: bool,
) -> Checked<()> {
    for dep in deps {
        let f = family(dep.sample);
        let data = inputs.capture(f);
        if data.lineage_overflow != 0 {
            return unknown(L::UnresolvedLossScope);
        }
        for (index, loss) in data.losses.iter().enumerate() {
            if loss.receive_time_us > root {
                continue;
            }
            let Some(scope) = loss.source_scope else {
                return unknown(L::UnresolvedLossScope);
            };
            if !same_namespace(scope.source, dep.sample.source)
                || scope.kind == Kind::Quality
                || (scope.kind != dep.kind
                    && scope.kind != Kind::RouteOnly
                    && !(trade
                        && matches!(scope.kind, Kind::Ordinary | Kind::RichTrade)
                        && dep.sample.source.provenance != IdentityProvenance::CompatibilityRoute))
            {
                continue;
            }
            if scope.source.source_generation < dep.sample.source.source_generation {
                continue;
            }
            if matches!(loss.cause_code, x if x==Cause::RecorderStartFailed as u16 || x==Cause::RecorderUnavailable as u16 || x==Cause::RecorderSaturated as u16)
            {
                continue;
            }
            if loss.receive_time_us == 0
                || !matches!(loss.cause_code, x if x==Cause::IngressFull as u16 || x==Cause::IngressDisconnected as u16)
            {
                return unknown(L::UnresolvedLossScope);
            }
            let retires = trade
                || scope.source.source_generation > dep.sample.source.source_generation
                || loss.receive_time_us >= dep.sample.receive_time_us;
            if gate_current && retires {
                return diverged(
                    "publication/loss/gate",
                    "observed current gate contradicts its selected ingress-loss boundary",
                    Some(Location::ObservationLoss {
                        family: f,
                        loss_index: index,
                    }),
                );
            }
        }
    }
    Ok(())
}
