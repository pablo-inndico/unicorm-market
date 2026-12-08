# Censored source outages with a bounded budget (2026-12-08)

The user decided this on 2026-12-08 through a decision card, choosing "Censurar,
con tope", and then wrote "Tienes permiso para ajustar lo que necesites, pero
eso si TDD". The change is source only. No capture was launched and nothing was
compiled on the Mac.

## Before

`sampled_worker` ended the study with `SOURCE_UNAVAILABLE_30S` or
`NATIVE_REFERENCE_UNAVAILABLE_30S` the first time either clock went more than
30 s without a fresh valid source or an accepted native reference. For a 112 h
campaign, that means any single gap ended the run. Binance alone closes every
WebSocket at 24 h, so a campaign sees at least four forced reconnects.

Calendar v3 inference already keeps every fragment together with its real time
gap: `has_irreversible_dependence_gap` is false for v3. A gap therefore only
needs to be excluded, not to end the run.

## After

The new module is `research/outage_budget.rs`, with policy `censored-outage-v1`.

- `last_good` is the older of two clocks: the last fresh valid source and the
  last accepted native reference.
- When `now - last_good` exceeds 30 s (`NATIVE_WATCHDOG_US`, unchanged), an
  outage episode opens. The driver censors once through the existing
  `suspend` path, which erases pending endpoints with reason `MissingInput`,
  and the study keeps running. No origin is created while the episode lasts,
  because origins come only from accepted references.
- The episode closes once both clocks are back within 30 s. Its full length,
  measured from `last_good`, is added to the censored total.
- The study ends with `SOURCE_OUTAGE_15M` if one episode exceeds 15 min, or with
  `CUMULATIVE_OUTAGE_2H` if all censored time together exceeds 2 h (about 1.8 %
  of 112 h).
- `source_outages` (episodes, censored_us, longest_us, open_us and the limits)
  appears in `reference_acceptance` in `status.json` and `failure.json`.
- `header.json` records `outage_policy`.

Not changed: Settings, schema, fingerprint, thresholds, counts, windows, the
30 s value itself, the anchor timeout, loop-top `CLOCK_REVERSED`, the
study-rejection disposition, and the Python supervisor.

The protocol string stays `adaptive-live-calendar-study-v3`. The termination
rule is recorded by `outage_policy` in the header, so a run under this binary
can be told apart from earlier v3 runs.

## Tests (new only, RED → GREEN)

- `outage_budget_spec.rs`: 5 cases. Four were RED against a stub that always
  answered Healthy; the fifth (a gap within 30 s is healthy) was the control.
- `outage_driver_spec.rs`, which runs the actual driver on the repair fixture:
  3 RED → GREEN. An episode censors once and the study continues; more than
  15 min still ends the study; a stale source opens an episode even while
  references are recent.
- `v2-runtime-service` (`roadmap-6-analysis`): 1254 pass. The only failures
  are the known baseline ones, the `maximum_regular_file_export_*` failure
  that also occurs on the unchanged baseline in this environment, and
  `process_probe_fixture`, which passes when run alone.
- Clippy and rustfmt report nothing new on the touched lines.

Receipts are in `evidence/outage-budget-2026-12-08/`.
