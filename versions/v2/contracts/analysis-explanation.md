# Deterministic explanation contract — 6.3.1

This module explains already calculated thesis/opportunity evidence. It does not
calculate a market metric, rerun inference, add a directional vote, estimate
confidence, admit a model or issue an action. The normative scope is Roadmap6
section2A and task6.3.1. A model-input flag means membership, not attribution.

## Inputs, outputs and ownership

`market_analysis::explain_analysis(input, thesis, opportunity, manifest, original,
context)` returns `Result<ExplanationSnapshot, InputReason>`. The input is the
exact original `Arc<AnalysisInputView>`; optional thesis/opportunity arguments
are references to the already published Arcs. Model manifest and original native
forecast request are required to qualify an available numerical opportunity.

The module reuses `validate_descriptive_thesis` and `OpportunitySnapshot::validate`.
Both retain their existing source, time, schema, horizon and original-request
rules. An available opportunity must reference the same original input Arc as
the explanation. If both sections qualify, required model readings must agree
in contract/value/reason/scope and source pointer. No mixed publication is hidden.

`ExplanationSnapshot` retains the SAME complete applied Settings Arc, original
input and only qualified section Arcs. Its six fixed rows carry stable English
code/text, native InputReason, descriptive relation and model-input membership.
`reading(metric)` borrows the exact original selected reading; `model()` borrows
the exact available model identity/version. No copy or recomputation of values,
units, windows, regional coverage, quantiles or model parameters occurs internally.
Missing model identity remains absent; a failed candidate is not invented.

```mermaid
flowchart LR
  Thesis[Existing thesis / native evidence references] --> Guard[Existing qualification / common original input / full Settings]
  Opportunity[Existing opportunity / exact model and request] --> Guard
  Guard --> Explain[Fixed six rows / stable codes and text / separate section reasons]
  Explain --> View[Optional external display DTO / exact references and values]
  View -. later 6.3.3 .-> Channel[Existing analysis cache / ANALYSIS1 / TUI]
```

## Meaning and failure rules

| Supplied evidence | Stable explanation |
| --- | --- |
| Matching nonzero book/flow signs | BOOK_FLOW_AGREE / Supporting |
| Opposite nonzero signs | BOOK_FLOW_CONFLICT / Conflicting |
| Measured zero prevents joint sign | NO_JOINT_DIRECTION / NonDirectional |
| One valid member without joint agreement | INDEPENDENT_READING |
| Spread, liquidity pair, fast/slow volatility | CONTEXT_ONLY; never extra votes |
| A model-required reading without supplied thesis | MODEL_INPUT; no implied direction |
| Rejected or absent reading | Native reason code/text, no made-up value |

All current InputReason variants have explicit stable code/text mappings.
Section headers preserve thesis agreement and opportunity availability separately.
A conflict can coexist with an unadmitted range; neither is converted into a
percentage or hidden by the other. The dominant unavailable reason uses fixed
display priority: opportunity failure first, then thesis failure. This priority
is not a strength ranking or an algorithmic decision score.

A stale/foreign/mixed supplied section is dropped with its explicit failure;
an independently valid other section remains. Without a qualifying thesis,
only model-required readings of a qualified available opportunity may appear.
Other readings remain unavailable. The explanation never repairs or reconstructs
an old thesis to recover partial context; its upstream owner supplies a fresh
thesis if needed. This preserves one semantic owner for every calculation.

`validate_explanation(snapshot, original_input, manifest, original, context)`
checks original/full Settings identity, current source authority, horizon/time,
header/row mapping and shared ownership before publication/reuse. Assessment
must follow the original input and both retained section assessment clocks.
Schema is1.
Expiry is the earliest retained section expiry and is never renewed by assembly.
An old result remains immutable audit material; a caller must validate it before
current reuse. An unavailable section's stored failure remains a diagnostic fact,
without retaining failed numerical authority. A forged row/code is rejected.

## External projection and roundtrip

Under the existing `operator-wire` feature, `operator_explanation` exposes
`project_explanation`, `encode_explanation` and `decode_explanation`. The caller
projects an already runtime-qualified explanation. The DTO is a display boundary,
not an internal Settings subset, analytical input or model admission interface.
It carries Settings revision/fingerprint, pair/H, original/assessment/expiry
clocks, separate section headers, exact available model/feature version and
six ordered native reference rows. Rows preserve namespace/definition, the CLOSED
MeasurementUnit vocabulary, source owner/route/generation/watermark/publication
and clock tuple, window/quality coverage/previous pair and represented region.

IEEE float bit fields preserve native values, regional endpoints and terminal
quantiles exactly across JSON, including negative zero. The adapter's `value()`
decodes that representation; it performs no unit conversion or market calculation.
This avoids changing global JSON/parser floating-point features. Representation
details are not operator-facing labels. UI text/roles/reasons are already supplied.

Frames are at most32KiB, schema/measurement versions are checked, arrays contain
exactly six rows, unknown/duplicate struct fields fail decoding, and text/model/
source fields have fixed bounds. Code/text/unit/schema/finite-range mismatches
are rejected. Header agreement must match the directional row relations; every
required model input must remain qualified while a forecast is available. These
are structural checks, without recomputing a sign. No decoded DTO reconstructs
domain references or authority.
6.3.3 must attach this optional view to the EXISTING ANALYSIS1 envelope and
preserve old readers; no socket, poller or service protocol is added in6.3.1.

## Resource and delivery boundary

The pure mapper uses fixed arrays/static strings and bounded original guards.
No I/O, lock, thread, queue, sleep, growing history or canonical callback exists.
Full retained original leases and metadata count under the SAME total8MiB and
caller remainder; common native input/Settings allocations are deduplicated.
A512KiB reserve covers bounded projection/codec scratch. This is conservative
requested ownership, not process RSS or an independent allowance per module.
Insufficient budget returns Capacity rather than truncating source coverage.

Default builds remain pure; market-analysis forwards the existing operator-wire
feature only for the optional codec/proof. No dependency, source/base/formula,
Settings schema, active service worker/TUI or existing test is changed.
Rollback removes the new unused exports/modules and feature forwarding only.
Source/version references preserve deterministic audit/replay interpretation;
there is no recorder, archive, dataset or old-session recovery change.

Technical validation is in [the audit](../audits/analysis-explanation.md).
Definition/provenance: [theory](../theory/analysis-explanation.md).
Next is6.3.2 outer composition over the existing lane/cache;6.2.2 and6.0c remain
their separate empirical admission/study gates. No predictive edge follows from
an explanation or passing technical tests.
