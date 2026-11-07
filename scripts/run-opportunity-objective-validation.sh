#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

"$repo_root/scripts/check-runtime-stabilization-slice.sh" \
  --allow-cross-family "pure objective contract plus isolated local CLI composition" \
  "versions/v1/crates/domain/src/phase3_opportunity_objective.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_objective/adequacy.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_objective/fingerprint.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_objective/selection.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_objective/terminal.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_objective/terminal_types.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_objective/types.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_objective/validation.rs" \
  "versions/v1/crates/domain/src/phase3_opportunity_objective_tests.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_objective_local.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_objective_local/headers.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_objective_local/lineage.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_objective_local/publication.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_objective_local/snapshot.rs" \
  "versions/v1/crates/realtime-runtime/src/opportunity_objective_local_tests.rs" \
  "versions/v1/crates/realtime-runtime/examples/phase3-shadow-campaign.rs"

cargo test -p domain phase3_opportunity_objective --lib
cargo test -p realtime-runtime opportunity_objective_local --lib
cargo test -p realtime-runtime delayed_snapshot_provider_does_not_block_the_submitting_runtime --lib
cargo test -p realtime-runtime connected_runtime_stops_on_its_explicit_deadline_while_external_work_is_pending --lib
