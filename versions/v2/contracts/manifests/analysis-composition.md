# Existing-lane analytical composition — 6.3.2 scope

Operator approved finishing integration with TDD, full shared Settings,
nonblocking runtime, no base rewrite or repeated approved suites.

## Authorized additive seams

New aggregate contract/compose function in analysis-contracts and market-analysis;
exports only. New runtime-service analysis_provider modules own bounded metadata
and a readonly native publication port. Existing EvidencePipeline/start/worker
receive cfg(roadmap-6-analysis) thin metadata hooks/reader field and alternate
worker entry preserving existing EvidenceWorkerContext and old entry signatures.
Native stage/calculators/queues/recorders/event authority/normalized APIs remain
unchanged. Metadata is emitted by that SAME existing evidence worker, not a new
collector, calculator, scheduler or source. Native EvidenceSnapshot remains the
existing publication; analytical reads clone it only at analytical cadence and
verify producer token/revision/time/Settings before and after a try_read.

Existing book_analysis worker/cache is reused. New composition wrapper owns one
worker job, uses the latest-only provider publication as its pending slot and
publishes ONE aggregate into the existing LaneCache. LaneCache type may be
mechanically extracted from the already long lane.rs; old book transition/formula
bodies stay unchanged. New cache/compose/native-capture modules plus thin startup
wiring in book_analysis.rs/main.rs; no other service ownership migration. Existing evidence worker command and
pipeline startup functions may be mechanically moved into private child modules
to keep changed production units below300 lines; signatures/native statements
remain unchanged except the listed feature-gated hooks. main.rs was already314
lines at HEAD and receives only two net lines of wiring; do not rewrite it to
repair an unrelated pre-existing ceiling. Existing
book proof compilation glue may add a module path only; old test bodies are not
edited/executed. New isolated composition fixture compiles actual production
modules; actual service and compatibility glue are compile-checked offline; no old tests run. Static guard adds new
source files to the same no-wait check, no exemption or weakening.

## Truthful lineage and authority

Context uses the actual cadence frame's book generation/sequence/region/clocks.
Window generation is absent until a full slow lookback of observed unchanged
source/policy can be certified; never label old retained history with today's
socket generation. Flow uses a processor-owner certification epoch (NOT transport
generation) and actual accepted aggregate-trade sequence; unknown/reset/loss or
late metadata invalidates the certificate. Liquidity records the actual accepted
current/previous depth pair and represented region; mixed generations do not
qualify. Legacy native values/units/quality/formulas are preserved.

All internal participants retain the SAME complete Settings Arc. Before publish
and cache read, current provider token/canonical Settings/source/expiry are
rechecked without waiting. Superseded/late/panicked/saturated analytical work
only degrades this surface. No duplicate model worker, socket, poller, queue or
raw archive. There is NO model selector or predictive activation: opportunity
remains NotAdmitted until separately approved6.5/6.2.2. Then6.3.3 exposes existing
cached outputs via the SAME ANALYSIS1/TUI, not another connection.

## Finite validation/resource budget

Initial new failing tests, minimal implementation, bounded new source/aggregate/
cache/failure/current-authority proofs only. <=32 cases/group; artificial clocks,
blocked analytical callback with real canonical/supervision progress <=3s/10s
parent; one <=2000-turn new-boundary cohort/20s. No Binance/source campaign,
unchanged source/book/estimator suite or model fitting. One owned offline target
<=1GiB/build<=600s, receipts<=2MiB and cleanup after sealing. Shared whole-analysis
<=8MiB includes provider/current/pending/running/cache native leases, analyzer
state, complete Settings, result and worker/codec reserves. Refuse capability
rather than truncate deep data. Scoped Clippy/format/ceilings, static units/V1/
stable-kernel/dependencies, strict OpenSpec and independent read-only review.

## Shared resource accounting

The existing8MiB whole-lane cap is NOT expanded. Book analyzer/history, full-depth
market lease and worker/codec reserves remain accounted by existing BookMetrics.
Deduct an additional fixed1MiB provider/overlap reserve before native composition.
At most128KiB per complete Settings allocation is admitted by this optional
provider (reserve/8); four overlapping retained revisions leave half that reserve
for fixed context/source metadata and temporary native leases. Refusal makes this
optional surface unavailable; no settings reduction or canonical-depth truncation.
One64-sample total-job latency distribution, current dispatch age in canonical
microseconds and conservative ownership are published in the SAME LaneCache.
These are internal observability facts;6.3.3 will attach them to the existing wire.

Native copy preflight in analysis_provider/budget.rs caps all six retained native
families at128KiB and64metrics/family BEFORE clone. This is a retention guard,
not a new formula, unit conversion or data reduction. The existing typed cache
read port is intentionally not consumed by the UI until6.3.3. Default and optional
service compilations and the old consumer's compile-only check are permitted.

## Independent-review corrections

Three finite regressions qualify Liquidity against the actual current canonical
generation (Flow keeps its independent owner epoch), stage Settings-change book
fields until the joint commit, and release optional book/cache ownership when
book plus provider reserves exhaust the combined8MiB cap. New private
book_analysis/composition/commit.rs may isolate cache commit/observability code;
book_analysis/lane/staging.rs may release only optional analytical owner state.
The native foundation/source contracts/calculators remain untouched.
