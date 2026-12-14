# Institutional Risk and Execution Controls Specification

## Purpose

Define independent safety, cost, execution, and monitoring controls inspired by institutional electronic-market practice while remaining simulation-only.

## ADDED Requirements

### Requirement: Risk SHALL be independent and fail closed for entry

Risk SHALL evaluate data quality, freshness, book validity, liquidity, volatility, exposure, loss budget, response time, and kill-switch state without depending on Intelligence approval.

#### Scenario: A safety input is unavailable

- **WHEN** a required input cannot be evaluated within its bounded budget
- **THEN** Risk SHALL veto new entry, identify the missed or unavailable input, and continue open-position supervision from in-memory state

### Requirement: Costs SHALL be explicit and non-overlapping

Execution assessment SHALL report fees, spread, slippage, impact, management erosion, target, stop, and timeout as separate components with units and provenance.

#### Scenario: Expected utility is negative

- **WHEN** the probability-weighted target/stop/timeout outcomes minus the explicit cost stack is negative
- **THEN** entry SHALL be rejected as economically insufficient, with the dominant component exposed

### Requirement: Open-position supervision SHALL differ from entry eligibility

Continuous Risk SHALL reassess an open position on every canonical event and MAY hold, reduce, take partial profit, or exit without waiting for a new entry evaluation.

#### Scenario: A short-lived adverse shock occurs

- **WHEN** the shock is below the configured persistence and safety thresholds
- **THEN** the position MAY remain open while the event and recovery evidence are recorded

#### Scenario: A persistent or severe shock occurs

- **WHEN** liquidity, volatility, freshness, or thesis invalidation crosses the configured safety boundary
- **THEN** Risk SHALL issue a protective action within its bounded response budget

### Requirement: Controls SHALL be observable and auditable

The runtime SHALL expose pre-trade checks, vetoes, response latency, kill-switch state, model/evidence status, and post-decision audit identity in structured form.

#### Scenario: An operator inspects a rejected candidate

- **WHEN** the candidate is not opened
- **THEN** the operator SHALL be able to distinguish thesis weakness, opportunity unavailability, execution cost, Risk veto, timeout, and audit degradation
