use super::*;
use v2_market_observation::{
    ObservationSnapshot,
    positioning::{
        GlobalAccountRatioDetails,
        state::GlobalAccountState,
        top_account::{TopTraderAccountRatioDetails, state::TopTraderAccountState},
        top_position::{TopTraderPositionRatioDetails, state::TopTraderPositionState},
    },
};
const P: u64 = 300_000_000;
#[path = "positioning_clock_spec.rs"]
mod clock_spec;

#[test]
fn observed_top_account_and_position_contexts_use_their_own_population() {
    let mut c = Capture::new();
    let account = account(&c, false);
    let position = position(&c, false);
    let at = 2 * P + 25;
    let mut snapshot =
        ObservationSnapshot::empty(c.settings.revision(), c.settings.fingerprint(), at + 1);
    let (raw, change) = account.snapshot_pair(at).unwrap();
    snapshot.top_account = Some(Box::new(v2_market_observation::TopTraderAccountPublication {
        raw, change, gate: v2_market_observation::positioning::top_account::snapshot::TopTraderAccountPublicationGate {
            ingress_generation: 1, ingress_authoritative: true,
        }, access_origin: None, access_blocked: false,
    }));
    let (raw, change) = position.snapshot_pair(at).unwrap();
    snapshot.top_position = Some(Box::new(v2_market_observation::TopTraderPositionPublication {
        raw, change, gate: v2_market_observation::positioning::top_position::snapshot::TopTraderPositionPublicationGate {
            ingress_generation: 1, ingress_authoritative: true,
        }, access_origin: None, access_blocked: false,
    }));
    let request = Request {
        top_account: Some(
            crate::TopTraderAccountPublicationContext::from_snapshot(&snapshot).unwrap(),
        ),
        top_position: Some(
            crate::TopTraderPositionPublicationContext::from_snapshot(&snapshot).unwrap(),
        ),
        ..Request::default()
    };
    c.close();
    let result = c.replay(request).unwrap();
    let O::ConditionalPublication(account) = result.top_account_publication else {
        panic!("F2 context");
    };
    let O::ConditionalPublication(position) = result.top_position_publication else {
        panic!("F3 context");
    };
    assert_eq!(
        &account.publication,
        snapshot.top_account.as_deref().unwrap()
    );
    assert_eq!(
        &position.publication,
        snapshot.top_position.as_deref().unwrap()
    );
    assert!(account.access_origin_reconstructed && position.access_origin_reconstructed);
}

macro_rules! fixture {
    ($name:ident, $state:ident, $family:ident, $details:ident, $long:ident, $short:ident,
        $constructor:ident, $context:ident, $project:path) => {
        pub(super) fn $name(c: &Capture, tamper: bool) -> $state {
            let mut owner = $state::new(c.settings.clone());
            for (n, ratio) in [(1, 1.0), (2, 3.0)] {
                let end = n * P;
                let source = SourceIdentity::new(
                    VenueId::Binance,
                    MarketFamily::UsdM,
                    PairIdentity::new("BTCUSDT").unwrap(),
                    SourceRoute::$family,
                    IdentityProvenance::PayloadVerified,
                    1,
                    c.settings.revision(),
                    c.settings.fingerprint(),
                );
                let fact = Observation::new(
                    ObservationHeader::new(
                        DataClass::ProviderAggregateSample,
                        ObservationFamily::$family,
                        ProviderSampleIdentity::new(source, 0, end, end + 10).unwrap(),
                        [],
                    ),
                    ObservationPayload::$details($details {
                        long_short_ratio: ratio,
                        $long: 0.4,
                        $short: 0.6,
                        period_us: P,
                        period_end_us: end,
                        request_started_us: end + 1,
                        request_sequence: n,
                    }),
                );
                let at = end + 20;
                assert!(owner.apply($project(fact).unwrap(), &c.settings, at));
                let change = owner.change_snapshot(at).unwrap();
                let mut metric = change.as_metric();
                if tamper && n == 2 {
                    metric.value = Some(9.0);
                    metric.availability = ObservationAvailability::Authoritative;
                    metric.limitations = LimitationSet::default();
                }
                c.record(ObservationRecord::$constructor(
                    fact,
                    metric,
                    crate::$context {
                        application_ordinal: change.application_ordinal.unwrap(),
                        admitted_at_us: at,
                    },
                ));
            }
            owner
        }
    };
}
fixture!(
    global,
    GlobalAccountState,
    GlobalAccountRatio,
    GlobalAccountRatioDetails,
    long_account_fraction,
    short_account_fraction,
    with_global_account,
    GlobalAccountRecordContext,
    Some
);
fixture!(
    account,
    TopTraderAccountState,
    TopTraderAccountRatio,
    TopTraderAccountRatioDetails,
    long_account_fraction,
    short_account_fraction,
    with_top_account,
    TopTraderAccountRecordContext,
    v2_market_observation::positioning::top_account::from_typed_observation
);
fixture!(
    position,
    TopTraderPositionState,
    TopTraderPositionRatio,
    TopTraderPositionRatioDetails,
    long_position_fraction,
    short_position_fraction,
    with_top_position,
    TopTraderPositionRecordContext,
    v2_market_observation::positioning::top_position::from_typed_observation
);

#[test]
fn all_three_populations_match_their_standalone_replayers_with_no_assumed_publication() {
    let mut c = Capture::new();
    let global = global(&c, false);
    let account = account(&c, false);
    let position = position(&c, false);
    c.close();
    let result = c.replay(Request::default()).unwrap();
    let at = result.assessed_at_us;
    assert_eq!(at, 2 * P + 20);
    assert_eq!(
        result.global_account,
        O::Reconstructed(global.change_snapshot(at).unwrap())
    );
    assert_eq!(
        result.top_account,
        O::Reconstructed(account.change_snapshot(at).unwrap())
    );
    assert_eq!(
        result.top_position,
        O::Reconstructed(position.change_snapshot(at).unwrap())
    );
    assert_eq!(
        result.global_account_publication,
        O::RecordedOnly(L::MissingPublicationContext)
    );
    assert_eq!(
        result.top_account_publication,
        O::RecordedOnly(L::MissingPublicationContext)
    );
    assert_eq!(
        result.top_position_publication,
        O::RecordedOnly(L::MissingPublicationContext)
    );
    let get = |f| {
        &result
            .captures
            .iter()
            .find(|(family, _)| *family == f)
            .unwrap()
            .1
    };
    let target = crate::GlobalAccountReplayTarget {
        assessed_at_us: at,
        source_generation: 1,
        application_ordinal: Some(2),
    };
    assert_eq!(
        result.global_account,
        O::Reconstructed(
            crate::replay_global_account_family_at(
                get(ObservationFamily::GlobalAccountRatio),
                c.settings.clone(),
                target
            )
            .unwrap()
            .unwrap()
        )
    );
    assert_eq!(
        get(ObservationFamily::TopTraderAccountRatio).records.len(),
        2
    );
    assert_eq!(
        get(ObservationFamily::TopTraderPositionRatio).records.len(),
        2
    );
}

#[test]
fn actual_observed_global_context_is_conditional_and_future_publication_is_rejected() {
    let mut c = Capture::new();
    let owner = global(&c, false);
    let at = 2 * P + 25;
    let (raw, change) = owner.snapshot_pair(at).unwrap();
    let mut snapshot =
        ObservationSnapshot::empty(c.settings.revision(), c.settings.fingerprint(), at + 1);
    snapshot.global_account = Some(raw);
    snapshot.global_account_change = Some(change);
    snapshot.global_account_publication_gate = Some(
        v2_market_observation::positioning::snapshot::GlobalAccountPublicationGate {
            ingress_generation: 1,
            ingress_authoritative: true,
        },
    );
    let context = crate::GlobalAccountPublicationContext::from_snapshot(&snapshot).unwrap();
    c.close();
    let request = Request {
        global_account: Some(context),
        ..Request::default()
    };
    let result = c.replay(request.clone()).unwrap();
    assert_eq!(result.assessed_at_us, at + 1);
    assert_eq!(
        result.global_account_publication,
        O::ConditionalPublication(change)
    );
    let error = c
        .replay(Request {
            assessed_at_us: Some(at),
            ..request
        })
        .unwrap_err();
    assert_eq!(error.first_divergent_input, "publication/global-account");
}

#[test]
fn finite_ratio_metric_tampering_is_reported_without_erasing_other_populations() {
    let mut c = Capture::new();
    let _ = account(&c, true);
    let _ = position(&c, false);
    c.close();
    let result = c.replay(Request::default()).unwrap();
    let O::Diverged(error) = result.top_account else {
        panic!("persisted finite metric must be recomputed");
    };
    assert_eq!(error.first_divergent_input, "top-account/1/2/metric/value");
    assert!(matches!(result.top_position, O::Reconstructed(_)));
}
