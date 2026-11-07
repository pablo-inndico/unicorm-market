#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
manifest="$repo_root/versions/v2/Cargo.toml"

cargo test --offline --release --manifest-path "$manifest" \
  -p v2-runtime-service --features roadmap-5e \
  observation_pipeline_spec::roadmap_5e_combined_load_contract_is_bounded \
  -- --ignored --exact --nocapture

cargo test --offline --release --manifest-path "$manifest" \
  -p v2-runtime-service --features roadmap-5e \
  observation_pipeline_spec::slice_c_load_spec::slice_c_real_owner_and_recorder_stay_inside_family_and_combined_budgets \
  -- --ignored --exact --nocapture

cargo test --offline --release --manifest-path "$manifest" \
  -p v2-runtime-service --features roadmap-5e \
  observation_pipeline_spec::rpi_depth_load_spec::rpi_maximum_payload_saturation_is_bounded_and_normal_book_recovers \
  -- --ignored --exact --nocapture

cargo test --offline --release --manifest-path "$manifest" \
  -p v2-market-dataset --features roadmap-5e \
  observation_spec::one_blocked_family_worker_saturates_without_delaying_another_family \
  -- --exact --nocapture

"$repo_root/versions/v2/scripts/check-roadmap-5e-equivalence.sh"

cargo test --offline --release --manifest-path "$manifest" \
  -p v2-runtime-service operator_publication_release_baseline_is_bounded \
  -- --ignored --nocapture

cargo run --offline --release --manifest-path "$manifest" \
  -p v2-runtime-core --example integrity_benchmark

cargo run --offline --release --manifest-path "$manifest" \
  -p v2-market-dataset --example dataset_benchmark

echo "Roadmap 5E numerical load, blocked-writer, equivalence, and frozen benchmark ring passed"
