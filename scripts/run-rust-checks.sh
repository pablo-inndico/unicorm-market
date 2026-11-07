#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mode="${1:-all}"
manifest_script="$repo_root/scripts/list-rust-manifests.sh"

if [[ ! -x "$manifest_script" ]]; then
  echo "Manifest discovery script is missing or not executable: $manifest_script" >&2
  exit 1
fi

manifests=()

while IFS= read -r manifest; do
  manifests+=("$manifest")
done < <("$manifest_script")

if [[ "${#manifests[@]}" -eq 0 ]]; then
  echo "No Rust manifests were found under versions/v1/crates/." >&2
  exit 1
fi

run_for_all() {
  local cargo_subcommand="$1"
  shift
  local cargo_args=("$@")
  local cargo_args_display=""
  local manifest

  if (( "${#cargo_args[@]}" > 0 )); then
    cargo_args_display=" ${cargo_args[*]}"
  fi

  for manifest in "${manifests[@]}"; do
    echo "Running: cargo $cargo_subcommand --manifest-path $manifest${cargo_args_display}"
    if (( "${#cargo_args[@]}" > 0 )); then
      cargo "$cargo_subcommand" --manifest-path "$manifest" "${cargo_args[@]}"
    else
      cargo "$cargo_subcommand" --manifest-path "$manifest"
    fi
  done
}

case "$mode" in
  fmt)
    run_for_all fmt --all --check
    ;;
  clippy)
    run_for_all clippy --all-targets -- -D warnings
    ;;
  build)
    run_for_all build
    ;;
  test)
    run_for_all test
    ;;
  all)
    "$repo_root/scripts/check-rust-file-length.sh"
    "$0" fmt
    "$0" clippy
    "$0" build
    "$0" test
    ;;
  *)
    echo "Usage: $0 [fmt|clippy|build|test|all]" >&2
    exit 1
    ;;
esac
