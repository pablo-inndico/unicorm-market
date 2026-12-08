# Stale recovery in place and grid reuse across generations (2026-12-08)

The user asked for this ("no por eso el sistema debe caerse, sino intentar
reconectar y continuar"). Source work only: no capture was launched, and
nothing was compiled on the Mac. Build and tests ran on a cloud copy of HEAD
cf7b457.

## Evidence that motivated it

Run `study-1796689958421249000` stopped with `NATIVE_REFERENCE_UNAVAILABLE_30S`
after 1308 s. Its `source_transport` trail shows 9 depth generations in 21 min:
3 were `canonical-rejection: freshness budget exceeded`, and the rest were
deep refreshes. The last one: the book went Stale, and the next delta
(U=…246562174, pu=…246562008) had already passed the adapter's exact
`pu == last u` check. The Stale book still refused it, which forced a new
generation. That generation took 14.95 s from Connecting to Streaming, and the
watchdog expired about 3 s later.

## Changes

| Id | Change | Files |
| --- | --- | --- |
| S1 | `LocalOrderBook::apply_delta` accepts a delta on a Stale book of the same generation. The normal U/u/pu checks run unchanged, and on Applied the book returns to Valid and counts `stale_recoveries`. A break still goes to GapDetected. An invalidated generation, an older generation, or a duplicate never restores the book. | `runtime-core/src/canonical_book.rs` |
| S2 | `AdapterConfig.known_grid`: the depth adapter starts from the grid the canonical book already holds (`known_depth_grid`, seeded in `start_futures_adapter`). Before this change, every new generation downloaded exchangeInfo again before the snapshot. A snapshot that does not fit the known grid drops it, so the next attempt fetches it again. | `market-data-binance/src/{adapter_contract,futures_worker,futures_transport}.rs`, `runtime-service/src/market_adapter_control.rs` |

Not changed: Settings, schema, fingerprint, thresholds, watchdogs, study
censoring, parser and formulas, and the REST client contract guard.

## Tests (new only, RED → GREEN)

- S1 `canonical_book/stale_recovery_spec.rs`: 4 RED → GREEN, plus 2 controls
  (older generation, invalidated generation) that are green before and after.
- S2 `futures_grid_spec.rs`: 1 RED (a seeded adapter fetched exchangeInfo) →
  GREEN, plus a control: an off-grid seed is dropped and fetched again.
  `market_adapter_control_spec.rs`: 1 RED → GREEN, plus 1 control.

Crate runs:

- `v2-runtime-core`: 172 + 3 + 1 pass.
- `v2-market-data-binance`: 281 pass, 1 failure. It is the known
  timing-sensitive `blocked_preselected_address_never_attempts_second_resolved_address`.
- `v2-runtime-service` (`roadmap-6-analysis`): 1244 pass, 6 failures. Three are
  the known baseline failures (`c1_repair_…`, two `rpi_depth_owner pressure_spec`).
  `maximum_regular_file_export_*` also fails on the unchanged baseline in this
  environment. The other two pass when run alone.

Clippy and rustfmt report nothing on the touched files, and every touched
file stays at or under 300 lines. Receipts are in
`evidence/stale-grid-repair-2026-12-08/`.
