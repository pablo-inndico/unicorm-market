# Silent market and spot streams

## Incident

Capture `study-1796755191275645000` (calendar-v3, launched 2026-12-08 18:39:51 UTC).

- 21:12:36 UTC: the depth route recorded a transport loss (generation 14 to 15) and recovered in about 4 s.
- About 21:12:30 UTC, the futures market socket (`/market/stream`: aggTrade, markPrice, forceOrder) and the spot socket (`:9443/stream`) stopped receiving data.
- Both sockets stayed ESTABLISHED with zero bytes in either direction (half-open). The service kept reporting both adapters as STREAMING with frozen event counts.
- `executed_flow` stayed "no futures aggressor trades" from 21:12:45 onward. All 820 slots through 22:21 were `MissingProvenance` on field 4 (ExecutedImbalance). The study stayed in Warming, and C1 stopped growing at 1,094.

## Cause

- `AdapterConfig::btcusdt_market()` had `stream_idle_limit: None`. The read loop never failed on silence, so the worker never reconnected.
- `SpotAdapterConfig` had no idle bound at all. It used a blocking `tungstenite::connect` and `socket.read()` with no timeouts, so a half-open socket blocked the worker forever.

The depth route was not affected because it already had a 5 s idle bound.

## Fix

- The market route gets `MARK_PRICE_IDLE_LIMIT` (10 s). `markPrice@1s` ticks every second, so 10 s of silence means 10 missed frames. That is a dead socket, not a quiet market.
- `route_config` drops the market bound when the route does not carry markPrice, for example liquidations only, so that a legitimately quiet route does not churn.
- The spot route gets `SPOT_STREAM_IDLE_LIMIT` (10 s). It connects through the same bounded transport as futures (`connect_bounded`, which bounds TCP connect, TLS and the WebSocket handshake), and its read timeout equals the idle bound.
- After a timeout, each route fails the attempt as a transport loss. The existing recovery loop then reconnects it, and the runtime replaces any worker that exhausts its budget.

## Tests

- `market-data-binance/src/stream_silence_spec.rs`: market default bound, silent market stream to a transport loss, spot default bound, silent spot stream reconnects, unanswered spot handshake does not block.
- `runtime-service/src/adapter_authority_spec.rs`: the market route keeps its bound with markPrice and drops it without.
- All 5 new tests in `stream_silence_spec.rs` were red before the fix. The default-bound and spot behaviour tests failed, and the silent-market behaviour test failed until it served exchangeInfo.
- `v2-market-data-binance`: all tests pass. `v2-runtime-service` (roadmap-6-analysis): 1256 passed. The only failures are the 4 known baseline failures: c1_repair, two rpi pressure_spec tests and process_probe_fixture.
