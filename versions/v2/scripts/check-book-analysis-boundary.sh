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
if rg -n 'market-analysis|analysis-contracts|model-artifacts' "$root/versions/v2/crates/runtime-core/Cargo.toml"; then
  echo "The data foundation must not depend on its analysis layer" >&2
  exit 1
fi
if rg -n '\.(lock|read|write)\(|market.dataset|std::fs|UnixStream|TcpStream' "$root/versions/v2/crates/runtime-service/src/book_analysis/lane.rs"; then
  echo "The optional lane must not wait for observers/storage or acquire sources" >&2
  exit 1
fi
# Additional composition/provider modules may only use nonwaiting publication locks.
if rg -n '\.(lock|write|recv|recv_timeout|join)\(|(native|metadata)\.read\(|std::fs|UnixStream|TcpStream|thread::(spawn|sleep)' \
  "$root/versions/v2/crates/runtime-service/src/analysis_provider.rs" \
  "$root/versions/v2/crates/runtime-service/src/analysis_provider" \
  "$root/versions/v2/crates/runtime-service/src/book_analysis/cache.rs" \
  "$root/versions/v2/crates/runtime-service/src/book_analysis/attachment.rs" \
  "$root/versions/v2/crates/runtime-service/src/book_analysis/composition.rs" \
  "$root/versions/v2/crates/runtime-service/src/book_analysis/composition" \
  "$root/versions/v2/crates/runtime-service/src/book_analysis/lane"; then
  echo "Analytical composition/provider must not wait or acquire sources" >&2
  exit 1
fi
if rg -n 'model-artifacts|std::fs|std::thread|recv\(|join\(' "$root/versions/v2/crates/market-analysis/Cargo.toml" "$root/versions/v2/crates/market-analysis/src/baseline_estimator.rs" "$root/versions/v2/crates/market-analysis/src/baseline_artifact.rs"; then
  echo "Inference must not depend on artifact I/O or workers" >&2
  exit 1
fi
echo "Book analysis dependency and nonblocking boundaries passed"
