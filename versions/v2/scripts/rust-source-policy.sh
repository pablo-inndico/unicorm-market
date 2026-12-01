#!/usr/bin/env bash
# Production size limits exclude only compiler-enforced, whole-file test modules.
v2_rust_test_only_file() {
  local first_line=''
  IFS= read -r first_line < "$1" || :
  [[ "$first_line" == '#![cfg(test)]' ]]
}
