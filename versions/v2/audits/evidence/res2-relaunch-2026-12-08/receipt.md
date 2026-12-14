# Calendar-v3 capture relaunch receipt (2026-12-08)

Fresh calendar-v3 live capture relaunched from the latest committed code. No
source code was changed.

## Build

- Commit: `42652f7` (branch `codex/integrate-top-account-observation`), clean tree
- Command: `cargo build --offline --locked --release --manifest-path versions/v2/Cargo.toml -p v2-runtime-service --features roadmap-6-analysis`
- Build time: 69 s (1m 09s release profile)
- Binary: `/tmp/unicorm-res2-live-runtime-service` (13,355,248 bytes)
- SHA-256: `192eb9b68830045bb89e510515451b3ae798de914ca4393ba7688e5073cfe51c`
- `versions/v2/target` removed after the copy.

## Launch

```
python3 -B versions/v2/fixtures/live-procedure-study/control.py start --mode study --calendar --binary /tmp/unicorm-res2-live-runtime-service
```

- Launched: 2026-12-08T18:39:51Z
- Study id: `study-1796755191275645000`
- Run dir: `versions/v2/.runtime/native-studies/study-1796755191275645000`
- PIDs: supervisor 27982, service 27987
- Calendar start: 2026-12-08T18:40:00Z (`start_us` 1796755200092995)
- First seal due: 2026-12-08T22:39:00Z (`seal_due_us` 1796769540092995)
- Calendar end: 2026-12-13T10:40:00Z (`end_us` 1797158400092995)

## Status excerpt (about 2 minutes after launch)

```
protocol=adaptive-live-calendar-study-v3 reason=Warming
observed=4 recorded=4 pending=4 mature=0 excluded=0 missed_slots=0 c1_eligible=0
last_fault=None source_outages.policy=censored-outage-v1 episodes=0 censored_us=0
```

## Header excerpt (`study/header.json`)

```
"schema":"native-live-procedure-calendar-v3"
"protocol":"adaptive-live-calendar-study-v3"
"outage_policy":"censored-outage-v1"
"endpoint_grace_us":2500000
"inference_policy":"calendar-bartlett-dwb-v1"
"required_counts":[166,167,167]
```
