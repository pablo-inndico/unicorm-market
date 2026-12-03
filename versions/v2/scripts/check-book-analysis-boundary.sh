#!/usr/bin/env bash
# The replaceable analysis layer cannot acquire sources or call observer/storage APIs.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
for crate in analysis-contracts market-analysis; do
  if rg -n 'UnixListener|UnixStream|TcpStream|std::fs|rusqlite|parquet|ratatui|crossterm|reqwest|tungstenite' "$root/versions/v2/crates/$crate/src"; then
    echo "Analysis boundary violation in $crate" >&2
    exit 1
  fi
done
if rg -n 'market-analysis|analysis-contracts' "$root/versions/v2/crates/runtime-core/Cargo.toml"; then
  echo "The data foundation must not depend on its analysis layer" >&2
  exit 1
fi
if rg -n '\.(lock|read|write)\(|market.dataset|std::fs|UnixStream|TcpStream' "$root/versions/v2/crates/runtime-service/src/book_analysis/lane.rs"; then
  echo "The optional lane must not wait for observers/storage or acquire sources" >&2
  exit 1
fi
echo "Book analysis dependency and nonblocking boundaries passed"
