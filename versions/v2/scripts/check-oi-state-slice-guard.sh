#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
guard="$repo_root/scripts/check-runtime-stabilization-slice.sh"
expected="Slice stays within hotspot family: v2_oi_continuation"
paths=(
  versions/v2/crates/market-observation/src/lib.rs
  versions/v2/crates/market-observation/src/open_interest.rs
  versions/v2/crates/market-observation/src/open_interest/reducer.rs
  versions/v2/crates/market-observation/src/open_interest/continuation.rs
  versions/v2/crates/market-observation/src/open_interest/continuation/validation.rs
  versions/v2/crates/market-observation/src/open_interest/continuation/quality.rs
  versions/v2/crates/market-observation/src/open_interest/continuation_spec.rs
)

expect_family() {
  local result
  if ! result="$("$guard" "$@" 2>&1)"; then
    echo "OI state guard rejected approved path(s): $result" >&2
    exit 1
  fi
  if [[ "$result" != "$expected" ]]; then
    echo "OI state guard did not assert its exact family: $result" >&2
    exit 1
  fi
}

expect_rejection() {
  local reason="$1"
  shift
  local result
  if result="$("$guard" "$@" 2>&1)"; then
    echo "OI state guard unexpectedly accepted $reason: $result" >&2
    exit 1
  fi
}

for path in "${paths[@]}"; do
  if [[ ! -f "$repo_root/$path" ]]; then
    echo "Approved OI state source is missing: $path" >&2
    exit 1
  fi
  expect_family "$path"
done
expect_family "${paths[@]}"
for path in \
  versions/v2/crates/market-observation/src/open_interest/continuation/codec.rs \
  versions/v2/crates/market-observation/src/reference/divergence.rs; do
  expect_rejection "unlisted domain path" "$path"
  expect_rejection "unknown path despite cross-family reason" \
    --allow-cross-family "fixture contract does not authorize unknown paths" "${paths[0]}" "$path"
done
runtime=versions/v2/crates/runtime-service/src/observation_pipeline/open_interest_owner.rs
expect_rejection "mixed known runtime family" "${paths[0]}" "$runtime"
mixed="$("$guard" --allow-cross-family "fixture explicit shared contract" "${paths[0]}" "$runtime")"
if [[ "$mixed" != "Cross-family slice allowed: fixture explicit shared contract" ]]; then
  echo "Explicit mixed-family contract changed: $mixed" >&2
  exit 1
fi
echo "OI continuation exact-family classifier regressions passed"
