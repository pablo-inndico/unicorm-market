use super::*;

/// Actual queued native observations without the worker's loss acknowledgement.
pub(super) fn observe_without_ack(w: &mut World, at: u64) {
    w.owner.begin();
    let context = w.context.snapshot();
    for offset in 0..3 {
        w.market.last_update_id += 1;
        w.market.last_exchange_time_us = at + offset;
        w.market.last_receive_time_us = at + offset;
        let event = MarketEvent::Depth(DepthDelta {
            symbol: w.market.symbol.clone(),
            first_update_id: w.market.last_update_id,
            final_update_id: w.market.last_update_id,
            previous_final_update_id: None,
            source_generation: w.market.source_generation,
            grid: w.market.grid,
            bids: vec![],
            asks: vec![],
            exchange_time_us: at + offset,
            received_time_us: at + offset,
        });
        w.stage.apply(&event, &w.market, &context);
        w.owner
            .observe_event(&w.s, &event, &w.market, w.stage.snapshot());
    }
    let event = MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: w.market.symbol.clone(),
            sequence: at + 1_000_000,
            event_time_us: at + 2,
            receive_time_us: at + 2,
            source_revision: w.s.revision(),
            source_fingerprint: w.s.fingerprint(),
        },
        side: AggressorSide::Buy,
        price: 10000.,
        quantity: 1.,
    });
    w.stage.apply(&event, &w.market, &context);
    w.owner
        .observe_event(&w.s, &event, &w.market, w.stage.snapshot());
    *w.native.try_write().unwrap() = w.stage.snapshot().clone();
    assert!(w.owner.flow.last.is_some());
    assert!(w.owner.pair.last.is_some());
}
