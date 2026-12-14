# Native live procedure campaign

Read `../../contracts/manifests/live-procedure-study.md` and
`../../audits/live-procedure-study.md` first. This supervisor uses the existing
local operator control port and optional native research consumer. Display/wire
responses are never training inputs. No direct exchange client or raw archive.

The operator's current execution authorizes ONE real statistical attempt. The
closed180s operational preflight stays separate; do not repeat it or run multiple
campaigns concurrently. Build Release before acquisition. Keep the computer and
network available; interruption is terminal and has no label restoration.

```sh
python3 versions/v2/fixtures/live-procedure-study/control.py start --mode study --binary /absolute/path/to/release/v2-runtime-service
python3 versions/v2/fixtures/live-procedure-study/control.py status --run /absolute/owned/run
python3 versions/v2/fixtures/live-procedure-study/control.py stop --run /absolute/owned/run
```

`start` prints the exact owned run path and supervisor PID. Each run records
source/binary/Settings hashes before its actual clock T. The local socket is a
short, uniquely owned `/tmp/unicorm-622-*.sock` path in `run.json`; the ordinary TUI
can attach with `V2_RUNTIME_SOCKET` pointing to that same path. Ctrl+P and typed
Settings/session controls remain the existing service commands. Changing the
study's Settings or stopping sources ends that campaign rather than amending it.

`study/status.json` reports bootstrap/evaluation counts, exclusions, native quality
and capture age; `monitor.json` is replaced rather than accumulated. Final
`result.json` distinguishes accepted handoff, rejected, inconclusive, interruption
and external availability. `termination.json` censors unresolved known indices;
it never invents a future endpoint. The supervisor never retries or extends a
study. The native actor seals one report, retires research and verifies the
existing current attachment before reporting `ACCEPTED_HANDOFF`.

112h bounds research, not inference response time. A failing bootstrap ends
before test. True rejection/inconclusive is a valid research outcome and cannot
close6.2.2. Successful handoff may keep the ordinary read-only service running;
restart stays NotAdmitted until a separate trusted recovery policy exists.

Bounds:16MiB research payload +4MiB immutable source provenance, one running
executable, service/supervisor sampled RSS512/64MiB; no raw book/trade recording.
The fixed active-window-v1 resource policy is131072 flow events plus one reserved
overflow slot. Legacy defaults/replay stay4096. It changes retention resources,
not formulas/windows/Settings/quality gates. Overflow stays explicit. All source,
limits and criteria are bound before future outcomes; no selected retry to PASS.

## Corrected sampled protocol

After the closed C1 input repair, `--mode study --sampled` explicitly selects
`adaptive-live-clock-sampled-study-v2`. Read `contracts/manifests/
sampled-procedure-study.md` before execution. It reuses the SAME saved pilot
Settings and native service port. One actual reference anchors T within30s;
bootstrap fails closed before4h, total protocol<=112h. A permanently closed
short common paired run stops early INCONCLUSIVE. All three source epochs and
original counts/scoring thresholds remain mandatory. No accepted test replay,
readiness retry, raw recording, base rewrite or automatic restart is required.
Status and interruption are handled by the existing `status`/`stop --run` commands.
