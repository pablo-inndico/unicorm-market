#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

"$repo_root/scripts/check-runtime-stabilization-slice.sh" \
  --allow-cross-family "pure collection contracts plus bounded read-only persistence and external local orchestration" \
  "versions/v1/crates/domain/src/phase3_opportunity_collection.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_collection/derivation.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_collection/fingerprint.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_collection/qualification.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_collection/terminal.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_collection/types.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_collection/validation.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_collection_tests.rs" \
  "versions/v1/crates/sqlite-adapter/src/opportunity_collection_source.rs" \
  "versions/v1/crates/sqlite-adapter/src/opportunity_collection_source/boundary.rs" \
  "versions/v1/crates/sqlite-adapter/src/opportunity_collection_source/query.rs" \
  "versions/v1/crates/sqlite-adapter/src/opportunity_collection_source_tests.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_collection_local.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_collection_local/lifecycle.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_collection_local/publication.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_collection_local/report_publication.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_collection_local/runner.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_collection_local_tests.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_collection_orchestration.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_collection_orchestration/cancellation.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_collection_orchestration_tests.rs" \
  "versions/v1/crates/realtime-runtime/examples/phase3-shadow-campaign.rs"

cargo test -p domain phase3_opportunity_collection --lib --release
cargo test -p sqlite-adapter opportunity_collection_source --lib --release
cargo test -p realtime-runtime opportunity_collection --lib --release
cargo test -p realtime-runtime delayed_snapshot_provider_does_not_block_the_submitting_runtime --lib --release
cargo test -p realtime-runtime connected_runtime_stops_on_its_explicit_deadline_while_external_work_is_pending --lib --release
cargo check -p realtime-runtime --example phase3-shadow-campaign --release
