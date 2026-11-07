# V2 Agent Boundary

This directory is the only active implementation area for the Market
Intelligence Workstation.

## Mandatory rule

All new or changed code, tests, contracts, fixtures, adapters, persistence,
runtime behavior, and console work MUST be created under `versions/v2/`.

`versions/v1/` is read-only reference material. Agents may inspect V1 to:

- understand an existing contract or formula;
- characterize behavior before migration;
- replay old inputs and compare outputs;
- identify reusable code and its known limitations.

Agents MUST NOT modify V1 source, tests, Cargo manifests, UI, docs, OpenSpec
history, generated files, or dependencies. If a V1 defect is discovered,
record it as a V2 migration risk or compatibility test; do not repair it in V1.

## Implementation order

Follow `openspec/project/roadmap.md` and the active V2 OpenSpec tasks. Do not
start market, intelligence, Risk, Entry, Execution, or console work before the
current phase exit gate is satisfied.

## Architecture

V2 core modules remain framework-agnostic and use ports for exchange, storage,
replay, simulation, and operator snapshots. The canonical runtime is
asynchronous and non-blocking. Settings are immutable while a session is open.
The TUI renders market and domain state only from versioned snapshots. It may
send typed Settings, session, and public-market-data lifecycle commands through
the operator control port, but it never mutates runtime state locally; the
headless runtime remains the validation and state authority.
