#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
manifest="$repo_root/versions/v2/Cargo.toml"
test_name="extension_off_equivalence_baseline_is_stable"
expected_fixture_sha256="f259ebf47f7bb6b94d9f30a27758c356e3413cd59d84643478e1663be2745b96"

cargo test --offline --quiet --manifest-path "$manifest" \
  -p v2-market-data-binance \
  spec::normal_compatibility_spec::normal_snapshot_grid_and_current_oi_keep_frozen_request_and_resolver_contract \
  -- --exact

cargo test --offline --quiet --manifest-path "$manifest" \
  -p v2-market-dataset \
  spec::semantic_replay_rebuilds_book_cadence_coverage_and_authority_identity \
  -- --exact

run_fixture() {
  cargo test --offline --quiet --manifest-path "$manifest" \
    -p v2-runtime-service "$@" "$test_name" -- --nocapture 2>/dev/null \
    | awk '/^ROADMAP_5E_EQ_/{print}'
}

without_extension="$(run_fixture --no-default-features)"
compiled_but_disabled="$(run_fixture --no-default-features --features roadmap-5e)"
expected_sections="ROADMAP_5E_EQ_SETTINGS
ROADMAP_5E_EQ_KERNEL
ROADMAP_5E_EQ_EVIDENCE
ROADMAP_5E_EQ_QUEUES
ROADMAP_5E_EQ_WIRE
ROADMAP_5E_EQ_DATASET"

without_sections="$(printf '%s\n' "$without_extension" | cut -d= -f1)"
compiled_sections="$(printf '%s\n' "$compiled_but_disabled" | cut -d= -f1)"
if [[ "$without_sections" != "$expected_sections" || "$compiled_sections" != "$expected_sections" ]]; then
  echo "Roadmap 5E equivalence guard failed: complete six-part fixture is missing" >&2
  exit 1
fi

if [[ "$without_extension" != "$compiled_but_disabled" ]]; then
  echo "Roadmap 5E equivalence guard failed: disabled extension changed the kernel" >&2
  printf '%s\n' "$without_extension" | shasum -a 256 | awk '{print "without extension sha256: "$1}' >&2
  printf '%s\n' "$compiled_but_disabled" | shasum -a 256 | awk '{print "compiled disabled sha256: "$1}' >&2
  exit 1
fi

fixture_sha256="$(printf '%s\n' "$without_extension" | shasum -a 256 | awk '{print $1}')"
if [[ "$fixture_sha256" != "$expected_fixture_sha256" ]]; then
  echo "Roadmap 5E equivalence guard failed: frozen normal replay/kernel golden changed" >&2
  echo "expected sha256: $expected_fixture_sha256" >&2
  echo "actual sha256:   $fixture_sha256" >&2
  exit 1
fi
echo "Roadmap 5E extension-off equivalence passed with six exact invariant sections: $fixture_sha256"
