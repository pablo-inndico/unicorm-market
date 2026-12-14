//! The status document says everything a monitor needs, as one JSON line.
use std::collections::BTreeMap;

use v2_market_data_binance::{AdapterDrops, RouteHealth, SilenceRestarts};

use super::*;
use crate::flow_status::LiveView;
use crate::flow_status::tally::{FlowTotals, TallyView};

pub(crate) fn view() -> StatusView {
    let recovering = RouteHealth::Recovering {
        cause: "transport".to_owned(),
        detail: Some("stream btcusdt@aggTrade silent for more than 30000 ms".to_owned()),
    };
    let flow = FlowTotals {
        candidates: 9,
        verdicts: BTreeMap::from([("observed", 5), ("opened", 1), ("vetoed", 3)]),
        vetoes_by_rule: BTreeMap::from([("NetUtility".to_owned(), 3), ("Spread".to_owned(), 1)]),
        closed_trades: 1,
        net_quote: -0.75,
        gross_quote: 1.5,
        net_bps: -2.5,
        gross_bps: 5.0,
        resumed: 1,
        taker_paths: BTreeMap::from([
            ("clock_stop".to_owned(), 2),
            ("fusion_target".to_owned(), 1),
        ]),
        passive_paths: BTreeMap::from([("fusion_not_filled".to_owned(), 4)]),
    };
    StatusView {
        process_started_us: 1_000,
        written_at_us: 2_000,
        settings_fingerprint: u64::MAX,
        routes: vec![RouteView {
            name: "futures_market",
            health: recovering,
            reconnects: 4,
            adapters: 2,
            silence_restarts: SilenceRestarts {
                trades: 3,
                route_idle: 1,
                ..Default::default()
            },
            queue_drops: AdapterDrops {
                depth: 7,
                liquidations: 2,
                ..Default::default()
            },
        }],
        rejected: [3, 2, 1],
        direction: RecordCounts {
            published: 40,
            dropped: 1,
            written: 39,
            failed: 0,
            failures: 0,
        },
        flow: Some(RecordCounts {
            published: 12,
            dropped: 0,
            written: 11,
            failed: 1,
            failures: 0,
        }),
        ledger: Some("restored".to_owned()),
        tally: TallyView {
            first_event_us: Some(500),
            last_event_us: Some(1_900),
            last_call: "warming_up_context",
            open_position: true,
            scope: Some("eth".into()),
            shadow_scope: Some("btc".into()),
            authority: 3,
            book_age_us: Some(4000000),
            book_observable: false,
            live: Some(live()),
            flow,
            uncounted: 2,
        },
        warm_up: WarmUp {
            observed_us: 1_400,
            timing: true,
            risk: true,
            thesis: true,
            context: false,
        },
        write_failures: 0,
    }
}

fn live() -> LiveView {
    LiveView {
        row: v2_direction_host::LiveRow {
            long_share: 0.75,
            short_share: 0.25,
            conflict: 0.5,
            context_for: 0.2,
            context_against: 0.0,
            thesis_net: Some(0.3),
            context_nets: [Some(0.4), None, Some(-0.1)],
            risk_net: None,
            timing_net: Some(0.8),
            move_state: "deteriorates".to_owned(),
            move_with: 0.1,
            move_against: 0.3,
            basis_bps: Some(-1.5),
            liquidation_imbalance: None,
            volume_ratio: Some(1.25),
            approach_bps: Some(3.0),
            approach_change_bps: Some(-0.5),
        },
        ceiling: Some(v2_direction_host::ZoneRow {
            distance_bps: 12.5,
            strength: 0.5,
            held: 2,
            broken: 1,
            absorbed_quote: 150_000.0,
            depth_ratio: 1.5,
            refill_share: Some(0.75),
        }),
        floor: None,
        pressure: Some(v2_direction_host::PressureRow {
            low_price: 100.0,
            high_price: 100.5,
            from: 1,
            elapsed_us: 4_000_000,
            pushed_quote: 80_000.0,
            push_rate: 20_000.0,
            depth_quote: Some(60_000.0),
            refill_ratio: None,
        }),
        no_trade: Some("Fusion(SideShareTooLow)".to_owned()),
        levels: v2_direction_host::LevelMap::default(),
        conviction: None,
        activity: None,
    }
}

const EXPECTED: &str = concat!(
    r#"{"format":"unicorm-flow-status/1","process_started_us":1000,"written_at_us":2000,"#,
    r#""settings_fingerprint":"18446744073709551615","first_event_exchange_us":500,"#,
    r#""last_event_exchange_us":1900,"routes":[{"route":"futures_market","#,
    r#""health":"recovering","cause":"transport","#,
    r#""detail":"stream btcusdt@aggTrade silent for more than 30000 ms","reconnects":4,"#,
    r#""adapters_started":2,"silence_restarts":{"depth":0,"trades":3,"mark_price":0,"#,
    r#""liquidations":0,"book_ticker":0,"route_idle":1},"queue_drops":{"depth":7,"trades":0,"#,
    r#""mark_prices":0,"liquidations":2,"spot_trades":0,"spot_quotes":0,"other":0}}],"#,
    r#""direction_records":{"published":40,"dropped":1,"written":39,"failed":0,"#,
    r#""publisher_failures":0},"warm_up":{"observed_us":1400,"timing":"ready","risk":"ready","#,
    r#""thesis":"ready","context":"warming_up","last_call":"warming_up_context"},"#,
    r#""live":{"long_share":0.75,"short_share":0.25,"conflict":0.5,"context_for":0.2,"#,
    r#""context_against":0,"thesis_net":0.3,"context_nets":[0.4,null,-0.1],"risk_net":null,"#,
    r#""timing_net":0.8,"move_state":"deteriorates","move_with":0.1,"move_against":0.3,"#,
    r#""basis_bps":-1.5,"liquidation_imbalance":null,"volume_ratio":1.25,"#,
    r#""approach_bps":3,"approach_change_bps":-0.5,"#,
    r#""ceiling":{"distance_bps":12.5,"strength":0.5,"held":2,"broken":1,"#,
    r#""absorbed_quote":150000,"depth_ratio":1.5,"refill_share":0.75},"floor":null,"#,
    r#""pressure":{"low_price":100,"high_price":100.5,"from":1,"elapsed_us":4000000,"#,
    r#""pushed_quote":80000,"push_rate":20000,"depth_quote":60000,"refill_ratio":null},"#,
    r#""levels":{"floor":null,"ceiling":null,"channel_width_bps":null},"conviction":null,"activity":null,"#,
    r#""last_no_trade":"Fusion(SideShareTooLow)"},"#,
    r#""chain":{"records":{"published":12,"dropped":0,"written":11,"failed":1,"#,
    r#""publisher_failures":0},"uncounted_by_status":2,"limit_ledger":"restored","#,
    r#""candidates":9,"verdicts":{"observed":5,"opened":1,"vetoed":3},"#,
    r#""vetoes_by_rule":{"NetUtility":3,"Spread":1},"open_position":true,"#,
    r#""positions_resumed":1,"closed_trades":{"count":1,"net_quote":-0.75,"gross_quote":1.5,"#,
    r#""net_bps":-2.5,"gross_bps":5},"paths":{"taker":{"clock_stop":2,"fusion_target":1},"#,
    r#""passive":{"fusion_not_filled":4}}},"measurement_scope":"eth","shadow_scope":"btc","observation":{"book":"blind","depth_age_us":4000000,"late":3,"duplicate":2,"foreign":1},"shadow_authority":"foreign_scope","status_write_failures":0}"#,
);

#[test]
fn the_document_says_everything_a_monitor_needs_as_one_json_line() {
    assert_eq!(render(&view()), EXPECTED);
}

#[test]
fn what_is_absent_is_null_and_text_is_escaped() {
    let mut view = view();
    (view.flow, view.ledger, view.routes) = (None, None, Vec::new());
    (view.tally.first_event_us, view.tally.last_event_us) = (None, None);
    view.tally.live = None;
    view.tally.shadow_scope = None;
    let text = render(&view);
    assert!(text.contains(r#""first_event_exchange_us":null,"last_event_exchange_us":null"#));
    assert!(text.contains(r#""routes":[],"#) && text.contains(r#""chain":null,"#));
    assert!(text.contains(r#""live":null,"#));
    assert!(text.contains(r#""shadow_scope":null,"#));
    // A rejected ledger keeps its reason, and odd text cannot break the line.
    let mut view = self::view();
    view.ledger = Some("limit ledger \"corrupt\"\n\\".to_owned());
    view.tally.flow.net_quote = f64::NAN;
    let text = render(&view);
    assert!(
        text.contains(r#""limit_ledger":"limit ledger \"corrupt\"\u000a\\","#),
        "{text}"
    );
    assert!(text.contains(r#""net_quote":null,"#));
    assert!(!text.contains('\n'));
}
