## 1. Channel-aware entry in the main flow

- [ ] 1.1 `operation-settings`: `channel` section, bounded, with spec.
- [ ] 1.2 `entry-signals::channel`: reading and `channel_edge` piece; spec for each definition, plus the shared piece invariants.
- [ ] 1.3 Register the piece in the engine; fusion spec: a rebound needs a second family, and outward flow blocks it.
- [ ] 1.4 `entry-flow::structure`: channel levels in `Around` and the breakout term, with spec.
- [ ] 1.5 `entry-flow::chain`: entry-leg rule, and the plan priced with that leg for Risk, with spec.
- [ ] 1.6 `execution-port`: Shadow resting state (fill through the touch, cancel at rest time, busy while resting), with spec; restart persists a resting order or cancels it explicitly.
- [ ] 1.7 `flow-report`: split by entry leg and by rebound, against the clock control.
- [ ] 1.8 Measurement run; report the validation gate.
