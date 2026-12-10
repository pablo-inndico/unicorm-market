# Single real operational pilot for6.2.2

This standalone client prepares one complete accepted Settings snapshot and uses
only existing SNAPSHOT/ANALYSIS1 operator telemetry from an owned instance of the
unchanged headless service. It is not a predictor input adapter, native feature
collector, historical recorder or statistical admission tool.

Preregistration: ../../contracts/manifests/live-validation-pilot.md. The operator
selected15minutes and explicitly accepts INCONCLUSIVE predictive admission.
No model scores, labels, confidence intervals or500-outcome comparison are inferred.

Build the actual service with roadmap-6-analysis and this client, offline and
locked, in /tmp/unicorm-real-validation-target with incremental/debuginfo disabled.
Run supervise.py once. It creates only an isolated /tmp/unicorm-real-pilot-PID
runtime/settings/socket directory, enables public capture through typed commands,
observes900s (or an earlier declared failure), then stops owned children. It refuses
a second execution through an atomic durable start marker, including unfinished
attempts. Work stops with15s reserved for bounded shutdown/polling inside960s. No source/TUI/domain
module is modified, and existing saved settings or datasets are untouched.

Limits:960s absolute,920compact samples,4MiB observer requested ownership, sampled
service/client RSS512/64MiB,2MiB trial files,256KiB service logs. Raw recording is
OFF. Missing analytical telemetry stays absent. Every response must match the
actual applied revision/hash/pair/H. Source unavailability, warming and predictive
inconclusive are separate from transport/resource/identity failures.

Only NEW tests contract.rs, transport.rs and deadline.rs execute. Tests use pure
clocks/byte streams and the existing owned10s process guard; no Binance dependency
or sleep for horizon maturity. Existing application libraries compile unchanged;
no previously approved test body/campaign is replayed.

Evidence and actual outcome: ../../audits/evidence/live-validation-pilot-2026-12-04/.
Final cleanup removes only this attempt's child processes, build target and trial
files after compact receipts are sealed. All production/admission work remains
subject to real procedure-level statistical evidence and independent controls.
