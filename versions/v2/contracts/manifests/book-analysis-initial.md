# Roadmap6 initial implementation manifest

Operator authorization: 2026-12-03, "vamos ahi, vamos a la implementacion".
Authorizes planned code/TDD slices, not an unbounded statistical campaign.

## Reuse audit

`LocalOrderBook::refresh_cache` already retains exact and display arrays up to
1000 levels/side. `LocalOrderBook::snapshot` shares those arrays through Arc;
`MarketStateSnapshot::selected_view` alone clips to visual rank. No extra book,
feed, cache rebuild or deeper source retention is necessary. Input age/validity,
symbol, generation, sequence, grid, checksum and actual represented endpoints
are available. Farther price coverage is not implied by rank count.

MarketSnapshot has receive/event clocks, not an atomic aggregate publication
clock or a provider descriptor. The outer analysis attachment must retain its
actual route and publication identity; it must not invent those in a calculator.
Exact event OFI and multi-source atomicity remain outside this book slice.

## Permitted change scope and order

1. Add Settings `book_analysis` policy to the complete runtime-core candidate,
   default disabled. Append schema10 after frozen schema9; preserve V5–V9
   decode/hash/wire, no-op save and CLOSED session rules. Update exhaustive owned
   allocation accounting. New fields add no ingestion/reconnect behavior.
2. Add independent `analysis-contracts` and `market-analysis` packages, tests
   and their V2 workspace membership. Base has no concrete analysis dependency.
3. Implement five pure calculators in the documented sequence, then outer
   optional publication/predictor/TUI integration under separate bounded proofs.

Settings touch set: runtime-core `settings.rs`, `settings/book_analysis*.rs`,
`settings/codec.rs`, `settings/codec/slice_c.rs`, `settings/positioning.rs`,
`settings/legacy_v5.rs`, `settings/footprint.rs`, shared hash helper visibility
in `settings/fingerprint.rs`, public export in `lib.rs`. Test-only fixture
loading is centralized so frozen positioning fixture bytes remain unchanged.
Additional direct struct literals require only the new default field. Frozen
literal V5–V9 fixtures must not change. Production schema selection is append-only.

Policy and all modules use the SAME complete immutable SharedSettingsSnapshot.
No private reduced config or duration conversion accessor is introduced.
Quantities/prices retain existing exact grid types; new metrics keep their own
version and do not reuse observation IDs. Recording and live execution unchanged.

## Finite proof and rollback

First RED is the new book policy suite, then minimal GREEN and one affected
Settings compatibility ring; no network, benchmark replay or workspace test.
One owned `/tmp/unicorm-roadmap6-target`, offline, bounded build/log budget from
the layer plan. Seal proof and remove owned artifacts before finishing.
Default policy selects the old schema; turning analysis off unplugs only its lane.
New schemas are read by the new runtime; older binaries reject schema10 explicitly
rather than interpreting its policy as a legacy record. Preserve original saved
records/backups when rolling back; never downgrade their bytes silently.
