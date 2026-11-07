# Project Agents Guide

This repository builds V2 of a local-first Market Intelligence Workstation: a quantitative decision system that watches markets, explains predictions, simulates outcomes, measures edge, and remains auditable before any live execution is allowed.

## Active version boundary

`versions/v1/` is frozen reference material. Do not implement, refactor, test,
or extend V1. All new code, tests, contracts, operator surfaces, and
documentation for the active product belong under `versions/v2/`. V1 may only
be inspected to reuse a proven contract or to write a migration note.

### Agent write boundary

Before editing any file, classify its path. If it is under `versions/v1/`,
`versions/v1/openspec/`, or a V1 historical archive, the agent is READ-ONLY:
no patch, formatting, generated file, test, dependency update, or rename is
allowed there. V1 can be used as a guide, characterization source, replay
fixture, or migration input. The destination of every new implementation and
every new test is `versions/v2/`.

## Mandatory Engineering Rules

1. All source code, comments, UI text, and documentation MUST be in English.
2. Production files SHOULD remain below 300 lines whenever reasonably possible.
3. Business and domain logic MUST NOT depend on Tauri, Binance, SQLite, CatBoost, or frontend frameworks.
4. External systems MUST be accessed through ports and adapters.
5. Every quantitative feature MUST include a definition, formula, theoretical source, and unit tests.
6. Every risk rule MUST be independently testable.
7. Intelligence MUST NOT bypass Risk.
8. Risk MUST be able to veto any trade.
9. Simulation and live execution MUST share the same Decision pipeline.
10. Live trading MUST remain disabled by default.
11. Market-data processing MUST be asynchronous and non-blocking.
12. Do not introduce an indicator or model without a hypothesis, source or rationale, and validation methodology.
13. Do not optimize against the test dataset.
14. Every model artifact MUST have a version and manifest.
15. Every decision MUST be reproducible from persisted inputs.
16. The V2 operator surface MUST render market and domain state only from versioned snapshots and MUST NOT calculate or mutate domain state locally. It MAY send typed Settings, session-lifecycle, and public-market-data lifecycle commands through the operator control port; the headless runtime validates and owns every resulting state change. SolidJS, Tauri, and browser UI are not active implementation paths.
17. No API secrets in source, logs, or SQLite.
18. New modules require unit tests.
19. Public interfaces require documentation.
20. Prefer composition over inheritance.

## Delivery Order

1. Establish domain contracts, ports, events, architecture rules, and ADRs first.
2. Parallelize only after the foundation is stable and documented.
3. Treat simulation-first validation as the product boundary for V2.
4. Add live execution only after market data, intelligence, risk, and paper execution are validated.

## Architecture Expectations

- Keep the system hexagonal and event-driven.
- Use SQLite for operational state and Parquet for high-volume market history.
- Keep the runtime local-first, auditable, reproducible, and explainable.
- Model the product as a quantitative decision system, not as a trading bot.

## Agent Workflow

- Use `openspec/` as the planning source of truth.
- Treat `openspec/project/roadmap.md` as the canonical work-order source. Every new or revised V2 OpenSpec change MUST update that roadmap with its supported phase, dependency order, exit gate, and explicit deferral status before its planning artifacts are considered complete.
- Read `openspec/project/roadmap.md` before changing architecture.
- Read `openspec/project/roadmap.md` before claiming phase completion.
- Read the active V2 change specs before starting parallel work.
- Read the V2 contracts under `versions/v2/contracts/` and the active OpenSpec specs when work touches runtime scope or milestone behavior.
- Prefer codebase-memory MCP tools for code discovery and impact analysis.

## Preferred Governance Skills

- Use `$tdd-implementation-guard` for production code changes that should land
  with explicit failing-proof, regression coverage, and widened validation.
- Use `$runtime-stabilization-guard` for parser, projection, entry timing,
  persistence analytics, desktop mapping, or other hot-path runtime work that
  must remain bounded, modular, and replay-safe.
