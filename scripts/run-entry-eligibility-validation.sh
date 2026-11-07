#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

"$repo_root/scripts/check-runtime-stabilization-slice.sh" \
  --allow-cross-family "offline eligibility diagnosis plus authority-neutral campaign successor publication" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic/aggregate.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic/classification.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic/invariants.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic/manifest.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic/provenance.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic/report.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic/successor.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic/types.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic_tests.rs" \
  "versions/v1/crates/domain/src/entry_eligibility_diagnostic_test_support.rs" \
  "versions/v1/crates/sqlite-adapter/src/entry_eligibility_codec.rs" \
  "versions/v1/crates/sqlite-adapter/src/entry_eligibility_manifest_builder.rs" \
  "versions/v1/crates/sqlite-adapter/src/entry_eligibility_records.rs" \
  "versions/v1/crates/sqlite-adapter/src/entry_eligibility_repository.rs" \
  "versions/v1/crates/sqlite-adapter/src/entry_eligibility_repository_support.rs" \
  "versions/v1/crates/sqlite-adapter/src/entry_eligibility_resolution.rs" \
  "versions/v1/crates/sqlite-adapter/src/entry_eligibility_runner.rs" \
  "versions/v1/crates/sqlite-adapter/src/entry_eligibility_source.rs" \
  "versions/v1/crates/sqlite-adapter/src/entry_eligibility_source_query.rs" \
  "versions/v1/crates/sqlite-adapter/src/migration_entry_eligibility.rs" \
  "versions/v1/crates/realtime-runtime/src/entry_eligibility_local.rs" \
  "versions/v1/crates/realtime-runtime/src/shadow_campaign_boundary_tests.rs" \
  "versions/v1/crates/realtime-runtime/examples/phase3-shadow-campaign.rs"

cargo test -p domain entry_eligibility --lib
cargo test -p sqlite-adapter entry_eligibility --lib
cargo test -p realtime-runtime entry_eligibility --lib
cargo test -p realtime-runtime shadow_campaign_boundary --lib
