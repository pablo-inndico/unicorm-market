# Tasks

- [x] 1.1 `direction-host::pressure` with spec: push, rate, depth of the side hit, refill ratio, replaced share on exit.
- [x] 1.2 Band memory keeps the replaced share per band; `PriceBand` and `ZoneStats` carry it, with spec.
- [x] 1.3 `zones.refill_strength`, off by default, weighing heat by the refill share, with spec.
- [x] 1.4 `direction-record-v4` with the pressure line and refill share; v3 still reads, with spec.
- [x] 1.5 `status.json` shows the pressure and the refill share.
- [x] 1.6 `v2-flow-report` ZONE TOUCHES table, with spec.
- [ ] 1.7 A clean run of about 24 hours and its ZONE TOUCHES report.
- [ ] 1.8 Operator decision on `zones.refill_strength` from that report.
