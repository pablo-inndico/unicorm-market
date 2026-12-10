# V2 Operator Guide

This guide describes implemented controls and current limits. The active product
collects/processes market data and publishes descriptive observations. It does
not predict, open positions, run Entry/Risk or submit exchange orders. Roadmap5E
is incomplete; [the roadmap](../../openspec/project/roadmap.md) is the work order.

## Start the service and attach the terminal

Run from the repository root, using separate terminals. These commands build/run
the actual two packages; they are documentation, not newly executed live proof.

```sh
cargo run --locked --manifest-path versions/v2/Cargo.toml -p v2-runtime-service --features roadmap-5e
```

```sh
cargo run --locked --manifest-path versions/v2/Cargo.toml -p v2-console --features roadmap-5e
```

Compile both with roadmap-5e when using the optional observation section. The
unfeatured console explicitly rejects an observation appendix; compiling the
feature does not enable disabled source policies. The service uses a Unix socket;
run one service per selected socket/path. No browser or desktop UI is involved.

| Variable | Actual default / effect |
| --- | --- |
| V2_RUNTIME_SOCKET | versions/v2/.runtime/runtime.sock; set the same value in service and console |
| V2_SETTINGS_PATH | versions/v2/.runtime/settings.snapshot; service Settings repository |
| V2_DATASET_PATH | Optional base-dataset root override; otherwise anchored to the V2 workspace .runtime/datasets/market-evidence |
| V2_MARKET_LIVE | Service startup public-feed switch only when equal to1; default disabled; Ctrl+P can change the switch while CLOSED |

Do not start an unrelated service on the same socket. Quitting the TUI detaches
that observer; the service/workers remain. Source availability must be read from
actual runtime state, not inferred from the command having started.

## Apply Settings and collect public data

1. Select Overview (`1`). If OPEN, close the session with `x`.
2. Select Settings (`3`). Choose pair/settings and use `m` for the supported
   memory-only policy if desired. This stages recording OFF; it is not an ON/OFF
   toggle and does not apply until `a`.
3. Press `a` to validate/persist/apply the complete candidate. Check accepted
   revision and fingerprint. Identical same-schema saves reuse their identity;
   editing a staged value does not mutate the applied snapshot.
4. While still CLOSED in Settings, use `Ctrl+P` to enable the public-feed switch.
   Plain `p` selects a pair; it is a different command.
5. Return to Overview (`1`) and use `o` to open a session from the applied
   snapshot. Inspect Market data (`2`) and Runtime health (`4`) for actual
   source generation, events/sequence, age, book readiness and queue progress.

A session pins one complete immutable Settings Arc. OPEN edits and feed-switch
changes are rejected by the runtime. To stop/reconfigure, close in Overview,
then use Settings controls and Apply as needed. A visible-depth change only
changes the display region; the canonical book still uses its L1000 policy.
Operation horizon, derived context windows and source sampler periods differ.
A cold start warms active windows from current inputs; no old history restore is
required or promised.

## Actual key map

Keys are case-sensitive and panel-scoped. The runtime validates every mutation;
a key pressed in another panel does not bypass that scope. `?` shows the hint.

| Panel | Keys | Meaning |
| --- | --- | --- |
| All | 1–5, j/k or arrows, Tab, q/Esc | Choose panel, move selection/focus, detach TUI |
| Overview (1) | o / x | Open / close session |
| Settings (3) | p; l/+; h/-; d; t | Pair selector; leverage up/down; visible depth; depth subscription |
| Settings | Ctrl+P; a; m | Public-feed switch; complete Apply; stage both recording flags OFF |
| Settings | f / F / G | Funding-policy sampler enable / poll / max-age |
| Settings | b / B / N | Provider-basis sampler enable / poll / max-age |
| Settings | g / J / K | Global-account sampler enable / poll / max-age |
| Settings | u / U / I | Top-account sampler enable / poll / max-age |
| Settings | v / V / Y | Top-position sampler enable / poll / max-age |
| Settings | s / F2-F8 | Sources page / seven explicitly staged observation flags |
| Settings | F9 | Positioning policy details / return to General |
| Market (2), Runtime health (4), Audit (5) | Navigation only | Snapshot consumers; no panel-owned domain calculation |

General is the default Settings page and shows the complete base configuration. Optional policy cards
are shown on the separate Positioning page (`F9`); `F9` returns to General. Existing
g/J/K, u/U/I and v/V/Y keys also focus that page before their typed edit is
dispatched. `s` and F2-F8 focus Sources instead. These are mutually exclusive
UI pages, not different Settings copies or new runtime configuration. Missing
policy replies cannot consume the General layout.

The policy cards distinguish staged, applied and runtime values. A configured
sampler is not a healthy sample. Provider age, receipt age, requested period and
observed cadence remain separate; ratios are provider facts and change is a
qualified V2 result.

## Observation activation

Fresh ObservationPolicy remains disabled. In Settings (`3`), press `s` for the
separate Sources page. F2-F8 also open that page before sending their staged edit.
Every command is Settings-only and the runtime rejects edits while OPEN. Use `a`
to apply the complete candidate while CLOSED; selected flags alone do not start
sources. Ctrl+P still enables/disables the public feed.

| Key | Selected policy |
| --- | --- |
| F2 | Executed-trade observation bridge |
| F3 | Independent RPI-inclusive L1000 depth source |
| F4 | Reference-price observation bridge |
| F5 | Current-open-interest observation bridge |
| F6 | Partial forced-liquidation observation bridge |
| F7 | Historical OI sampler; dataset-only, not current OI |
| F8 | Observation appendix display |
| s | Return to General Settings |

The page aligns SELECTED and RUNTIME flags and shows the applied revision/hash,
session lock, runtime capability and public-feed control. ON means configured,
not healthy or live. Use Market data/Audit for actual availability, source age and
limitations. UNCONFIGURED requires Apply; an identity mismatch shows refreshing;
a failed query shows unavailable. Feature-OFF runtime rejects the new edits.

Apply never silently enables another bridge or recording. For example, F2 enables
only the executed-trade bridge; use F8 separately to request observation display.
Existing g/u/v/f/b still control their own sampler policies. Recording remains
separate and OFF for fresh bootstrap; history collection does not enable retention
or old-session restoration. Existing saved settings restore exactly. Both binaries
should use the documented roadmap-5e build commands for observation rendering.

The query reuses the bounded nonblocking transport, with one100ms deadline and a
512-byte OC1 response body. It replaces the policy-card query group while Sources
is visible. It never adds a source-processing dependency on terminal rendering.
See the [source-control contract](contracts/operator-source-controls.md). This
repairs the configuration gap originally recorded in findings312; it does not
qualify public Binance connectivity or the remaining combined5E gates.

## What the panels mean

| Panel | Runtime information | Readiness rule |
| --- | --- | --- |
| Overview | Attachment/session, selected/applied identity and current collection summary | Session and source state are different; no trade gate or prediction is implied |
| Market data | Runtime price/book views, source identity/sequence, retained depth and current evidence | Validity/coverage/freshness must be present; displayed price alone is insufficient |
| Settings | Staged/applied policy, revision/hash, source and cadence controls | Apply while CLOSED; runtime owns acceptance/deduplication |
| Runtime health | Unified queues, lag/distributions, deadline/service/capture diagnostics | NO_SAMPLES/WARMING is not measured0; SATURATED identifies a bounded consumer under pressure |
| Audit / replay | Optional versioned5E source facts, descriptive metrics and quality where enabled | Raw facts, V2 result and operational state remain separate; no local replay/metric fabrication |

State/color labels reflect supplied runtime state. Authoritative means qualified
descriptive data at its assessment time, not profitable or safe to trade. Partial
means a limitation exists; unavailable can be disabled, unconfigured, stale,
credential-missing, rate-limited or lost, with its actual reason. Historical OI
shows dataset status/counts only, never backdated current numeric OI.

The ordinary Unix snapshot/command exchange now has one100ms absolute budget,
including the existing decoder, and a1MiB reply-body ceiling. Progress cannot
renew that deadline. On failure the screen retains the entire last domain
snapshot and labels it LAST SNAPSHOT / OPERATOR READ UNAVAILABLE, with its reason;
before any receipt it shows NO SNAPSHOT. LIVE PUBLIC is hidden until a new valid
receipt arrives. These are operator-transport labels, not recalculated domain
quality. Existing policy refreshes retain their separate100ms allowance. Host
scheduling can delay execution; the deadline rejects late results rather than
preempting the operating system. See the [transport contract](contracts/operator-snapshot-transport.md).

A command timeout means its outcome is unconfirmed: the backend may have already
applied it. Observe the next snapshot before manually trying again. The console
never automatically replays a toggle, Apply or lifecycle command. A local socket
failure is not evidence of a Binance connection or market-processing defect.

## Optional recording and credentials

Active windows operate without recording. Fresh bootstrap stages base and
companion recording OFF; existing saved preferences remain exact. `m`, then `a`
while CLOSED is the current supported recording-disable control. It does not
delete stored datasets. Exiting a TUI does not drain recording queues.

Base captures are Parquet; companion observation/RPI records use their own typed
binary segments/manifests. Physical completion is separate from semantic
completeness and current source readiness. Read the
[publication/recording contract](contracts/observation-publication-and-recording.md)
for capture identity, retention, loss and replay restrictions. Full old-session
restoration is deferred. Current301 shows healthy live RPI with failed optional
capture; the combined gate remains open.

F2/F3 access is opt-in and process-only. The service recognizes
`--top-account-credential-stdin` and `--top-position-credential-stdin` after the
Cargo `--` separator; each reads one bounded stdin record, F2 before F3 when
both are requested. No ambient credential lookup or Settings/TUI secret editor
is provided. Without a supplied capability the respective source is unavailable;
public collection remains independent. Do not put credentials in source, command
arguments, Settings, logs or datasets. No credential live proof is claimed here.

## Disable, compatibility and rollback

- Close the session before source/settings changes. Use the owning sampler key
  and Apply to disable its policy; use Ctrl+P while CLOSED for the public feed.
- Use memory-only staging plus Apply to stop optional recording for the next
  applied policy; existing files/readers remain intact.
- Build/run both packages without roadmap-5e for the compiled-out observation
  path. Feature exclusion does not rewrite saved Settings; older/unsupported
  operator sections fail explicitly rather than becoming healthy empty data.
- Preserve accepted Settings and capture identities when changing binaries.
  A source-family rollback requires its exact manifest/compatibility evidence;
  do not migrate or format V1. The TUI is detachable independently of the service.

## Verification commands and current limits

For a changed slice, select its focused test first; reuse unchanged accepted
receipts. The final workspace/release/live rings remain explicit roadmap tasks.
The following commands are available, not automatically executed by this guide:

```sh
openspec validate complete-market-observation-foundation --strict
bash versions/v2/scripts/check-roadmap-5e-boundaries.sh
bash versions/v2/scripts/check-measurement-units.sh
cargo test --locked --manifest-path versions/v2/Cargo.toml --workspace --features roadmap-5e
cargo clippy --locked --manifest-path versions/v2/Cargo.toml --workspace --all-targets --features roadmap-5e -- -D warnings
```

Do not launch a long live/load test just because a field is unavailable. Retain
actual transport/provider errors, distinguish them from a deterministic internal
failure and continue independent work. No unchanged retry loop. See
[failure classification](audits/failure-classification.md) and
[RESUME](audits/RESUME.md) for accepted proofs, current failed gates and the next
justified action. Documentation never closes a failed or unobserved runtime gate.


## Optional Roadmap6 book analysis

Build BOTH service and console with `--features roadmap-6-analysis` (includes5E).
One existing runtime.sock carries `ANALYSIS1`; no extra daemon/source is needed.
Close session in Overview (`1`, `x`), then Settings (`3`, `F10`). `e` stages enabled;
`w` cycles band presets; `c` cadence; `r` concentration threshold; `z` minimum
coverage; `n` depletion; `R` recovery. `a` applies the COMPLETE candidate while
CLOSED. The header retains revision/hash and SELECTED/RUNTIME columns. Rejected
edits show their runtime reason; they do not create an applied configuration.
`F10` returns to normal Settings; `Ctrl+P` still starts/stops public capture.
Settings `p` remains pair selection outside the book drawer. Open a session with
existing Overview controls after Apply if needed. No settings hot mutation.

Panel `6` contains five pages (`[` / `]`): depth/imbalance, cumulative quote depth,
concentration/interior spacing, sampled additions/reductions/recovery, and sampled
persistence. Amounts are quote asset, distances bps, shares/occupancy Ratio and
times microseconds. Columns share one layout. Only imbalance uses a magnitude
bar; ratios, clocks and missing reasons are supplied by the runtime. Recovery
references its frozen midpoint/sequence, not today's distance band. Sampling
cannot classify cancellation versus execution or prove individual-order lifetime.

DISABLED means applied policy OFF; WARMING means no eligible publication/window;
UNAVAILABLE/STALE identifies source/configuration/freshness failure; DEADLINE,
FAULT and BUDGET are isolated analysis failures. `--` is missing, never zero.
Percentiles show NO_SAMPLES/WARMING/READY independently of feature readiness.
An old runtime may report unsupported ANALYSIS; existing market/Settings/session
views continue. `q` detaches without stopping ingestion. Recording is not required.
