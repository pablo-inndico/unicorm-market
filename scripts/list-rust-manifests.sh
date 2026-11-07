#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

find "$repo_root/crates" -mindepth 2 -maxdepth 2 -name Cargo.toml -type f | sort
