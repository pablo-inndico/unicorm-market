<p align="center">
  <img src="docs/assets/readme-hero.svg" alt="Unicorm Market — local-first market observation workstation" width="100%" />
</p>

# Unicorm Market — V2

A local-first Rust market-data workstation with a headless service and a separate
Ratatui terminal interface. V2 is the active implementation; `versions/v1/` is
frozen reference material. New code, tests and product documentation belong to
[versions/v2](versions/v2/).

## Current product

V2 collects public Binance data, normalizes source identity/units, reconstructs
the canonical normal book and an independently owned RPI book when configured,
maintains bounded active windows, calculates descriptive metrics and publishes
versioned facts/quality snapshots. Settings/session/public-data commands are
validated by the service; the TUI renders its state and never owns calculations.

This is the data-foundation stage. Intelligence, Risk, Entry, position execution
and live orders are not enabled. Formula implementations and literature do not
establish predictive edge or profitability.

Roadmap5D and Roadmap5E are closed: **115/115 original5E tasks accepted**, including
the final independent architecture, data-integrity and performance audit. The implemented boundary is acquisition,
normalization, bounded active state and descriptive metrics, with no trading
or prediction authority.

| Verification | Accepted result |
| --- | --- |
| Combined60s load9.5 | All original rates, burst, blocked-writer, fairness, latency and exact-loss gates pass; independent656 |
| Release ring9.13 | Original hard limits, local/global memory and semantic replay covered; independent664 |
| Memory under combined load |11.8MB final/60.5MB high-water including producer stacks, below64/96MiB |
| Real-source retirement |3s observation,4.1s stop within20s; ordinary owner sealed cleanup-Ok and normal-depth channel retirement |
| Functional/compatibility | Prior source-bound workspace and exact six-section OFF proofs reused; no blanket rerun |
| Independent audit/closure |Whole9.17 approved672;22requirements/111scenarios/115tasks reconciled675; owned artifacts removed674 |

Read the [release assessment](versions/v2/audits/release-ring-closure.md),
[final audit](versions/v2/audits/foundation-independent-audit.md),
[completion](versions/v2/audits/roadmap-5e-completion.md) and
[validation report](versions/v2/audits/roadmap-5e-validation.md) for exact
source identities, cohorts and limitations. These measurements do not guarantee
latency on every future host schedule. Historical failed runs remain recorded.

The [real-source report](versions/v2/audits/public-observation-live.md) retains
330s acquisition/330 cache publications and explicit RPI-bootstrap/Funding-policy
unavailability. The short stop proof does not claim every source was healthy or
every legacy thread individually joined. Credential-required live tests remain
opt-in without supplied keys; deterministic fixtures are the accepted default.

The canonical [roadmap](openspec/project/roadmap.md),
[active tasks](openspec/changes/rebuild-headless-market-workstation/tasks.md)
and [continuation](versions/v2/audits/RESUME.md) retain current acceptance status.

## Start V2

Run from this repository root, in two terminals:

```sh
cargo run --locked --manifest-path versions/v2/Cargo.toml -p v2-runtime-service --features roadmap-6-analysis
```

```sh
cargo run --locked --manifest-path versions/v2/Cargo.toml -p v2-console --features roadmap-6-analysis
```

In the TUI, close the session in Overview (`1`, `x`), configure/apply in Settings
(`3`, `a`), enable the public-feed switch there with `Ctrl+P`, then open the
applied session in Overview (`1`, `o`). `q` detaches the TUI; the service continues.
Plain `p` selects the pair. Both programs use `V2_RUNTIME_SOCKET` and default to
`versions/v2/.runtime/runtime.sock`.

Compiling5E does not enable every source. General Settings keeps the base configuration
visible; `F9` opens Positioning policy details. In Settings, `s` opens Sources;
`F2`–`F8` stage the seven observation flags and `a` applies the complete snapshot
while the session is CLOSED. ON is configuration, not proof that data is arriving.
Existing saved policies restore exactly. See the [operator guide](versions/v2/operator-guide.md) for the
actual controls, configuration limits, refresh behavior, source/access state,
recording disable, rollback and verification commands.

## Roadmap6 book analysis

The five descriptive book families are attached as an optional analysis layer:
depth by distance, band imbalance, aggregate concentration/interior spacing,
sampled same-price persistence, and fixed-region depletion/recovery. All use the
SAME complete applied Settings Arc and canonical depth up to L1000. This closes
the 24-task book slice, not the remaining prediction/model work in Roadmap6.

With the feature above, close the session, open Settings (`3`, `F10`), stage
analysis with `e` and use existing `a` Apply. `Ctrl+P` still controls public data.
Panel `6`, with `[` / `]`, shows five pages and explicit disabled/warming/stale/
budget reasons. Persistence needs its declared fast window; recovery needs an
observed depletion episode. No episode is not zero recovery.

```mermaid
flowchart LR
  Book[Existing canonical L1000 book] -. latest eligible snapshot .-> Lane[One optional bounded analysis lane]
  Settings[Complete applied Settings Arc] --> Lane
  Lane --> Cache[One immutable five-family result]
  Cache --> Port[Typed predictor selection port]
  Cache --> Channel[ANALYSIS1 on existing runtime.sock]
  Channel --> TUI[Panel 6 / Settings F10]
```

No per-module socket, collector or independent predictor feed was added.
[Channel standard](versions/v2/contracts/analysis-channel.md),
[predictor contract/study gate](versions/v2/contracts/book-predictor-extension.md),
and [attachment validation](versions/v2/audits/roadmap-6-book-attachment.md)
document provenance, bounds and remaining statistical approval. Editor tasks in
VS Code and Zed enable the feature; `V2: Test book attachment only` runs only the
new scoped checks and removes its owned build artifacts.

The next internal slice,6.1.1–6.1.3, is also complete: versioned native baseline
contracts, causal admission and exact six-input selection, with the same complete
Settings and input Arcs. No new forecast is activated. Estimator implementations
6.1.4 are next; [input contract](versions/v2/contracts/baseline-input-selection.md)
and [validation](versions/v2/audits/baseline-input-selection.md) record provenance
requirements, finite checks and the separate statistical approval gate.

## Data and ownership flow

```mermaid
flowchart LR
  Sources[Existing adapters and sibling sources] --> Owners[Canonical / independent source owners]
  Owners --> State[Bounded active RAM state and pure descriptive reducers]
  State --> Snapshot[Immutable provider facts / V2 metrics / quality]
  Snapshot --> TUI[Versioned operator cache and detachable TUI]
  Owners -. optional capture .-> Storage[Base Parquet and typed companion records]
  Storage --> Replay[Causal offline verification]
```

The diagram shows responsibilities. The normal book uses its L1000 policy;
selected visible depth only changes presentation. RPI has independent sequence
and recovery ownership. Descriptive metrics have one declared owner/version.
Missing, partial, stale, lost or credential-unavailable data stays explicit.

Active windows run in memory. Fresh recording defaults OFF; old saved preferences
remain unchanged. Full previous-session recovery is deferred. Optional storage
and operator consumers remain distinct from the current live book; partial
capture cannot claim complete semantic replay. Legacy lifecycle limits and each measured cohort remain explicit in the
validation report.

## Read the current contracts

| Topic | Document |
| --- | --- |
| Operating the actual service/TUI | [Operator guide](versions/v2/operator-guide.md) |
| Construction and accepted component evidence | [V2 guide](versions/v2/README.md) |
| Ownership, source manifests and nonblocking flows | [Foundation contract index](versions/v2/contracts/market-observation-foundation.md) |
| What is acquired, reused, dataset-only or deferred | [Source ledger](versions/v2/contracts/observation-source-delivery-ledger.md) |
| Provider facts versus normalized values, metrics and quality | [Data dictionary](versions/v2/contracts/observation-data-dictionary.md) |
| All11 descriptive metric identities | [Formula catalog](versions/v2/theory/observation-formula-catalog.md) |
| Online publication and actual persistence formats | [Snapshot/recording contract](versions/v2/contracts/observation-publication-and-recording.md) |
| Project-wide additive evolution | [ADR0007](versions/v2/adr/0007-stable-kernel-additive-extension.md) |
| Ingress, RPI, OI, reducers and companion storage | [ADR0008](versions/v2/adr/0008-observation-ingress-and-companion-storage.md) |
| Settings Sources page and typed activation | [Source controls](versions/v2/contracts/operator-source-controls.md) |
| Complete immutable Settings and canonical units | [Settings](versions/v2/contracts/settings.md), [measurements](versions/v2/contracts/measurements.md) |
| Recorded latency distributions and exact limits | [Distribution coverage](versions/v2/audits/distribution-coverage.md) |
| Accepted quality gate9.10;106/115 tasks complete | [Quality evidence](versions/v2/audits/quality-gate.md) |
| Avoid unchanged retries and guessed repairs | [Failure classification](versions/v2/audits/failure-classification.md) |

## Development boundary

Follow [AGENTS.md](AGENTS.md), [V2 boundaries](versions/v2/AGENTS.md) and the
active OpenSpec artifacts. Use TDD for production changes, reviewed exact source
scopes for compatible kernel touches, bounded nonblocking handoffs and explicit
source/Settings/capture provenance. Reuse already accepted unchanged proofs.
Required final workspace, compatibility, benchmark, live and independent audit
gates remain open until their evidence actually passes.

No V1 implementation, browser UI, hidden configuration migration or implicit
source activation belongs to active V2 work. The principal README's previous
mixed V1/V2 text is preserved in the documentation preimage under V2 audit
evidence; frozen V1/reference material is not rewritten.
