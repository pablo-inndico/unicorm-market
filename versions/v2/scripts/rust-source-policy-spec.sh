#!/usr/bin/env bash
set -euo pipefail
policy_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$policy_dir/rust-source-policy.sh"
fixture_root="$(mktemp -d "${TMPDIR:-/tmp}/v2-source-policy.XXXXXX")"
trap 'rm -rf "$fixture_root"' EXIT
cases=0
check_header() {
  local label="$1" expected="$2" contents="$3" actual=production
  printf '%s' "$contents" > "$fixture_root/case.rs"
  if v2_rust_test_only_file "$fixture_root/case.rs"; then actual=test; fi
  if [[ "$actual" != "$expected" ]]; then
    printf 'FAIL %s: expected %s, got %s\n' "$label" "$expected" "$actual" >&2
    exit 1
  fi
  cases=$((cases + 1))
}
check_header exact test $'#![cfg(test)]\nfn helper() {}\n'
check_header no-final-newline test '#![cfg(test)]'
check_header production production $'pub fn run() {}\n'
check_header comment production $'// #![cfg(test)]\nfn run() {}\n'
check_header string production 'const TEXT: &str = "#![cfg(test)]";'
check_header second-line production $'// header\n#![cfg(test)]\n'
check_header broader-feature production '#![cfg(any(test, feature = "test-support"))]'
check_header cfg-attr production '#![cfg_attr(test, allow(dead_code))]'
check_header inverted production '#![cfg(not(test))]'
check_header other-condition production '#![cfg(all(test, unix))]'
check_header trailing-text production '#![cfg(test)] // another attribute spelling'
check_header empty production ''
printf 'PASS %s source-classification controls; no network or Cargo\n' "$cases"
