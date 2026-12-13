## 1. Channel-aware entry in the main flow

- [x] 1.1 `operation-settings`: `channel` section, bounded, with spec.
- [x] 1.2 `entry-signals::channel`: reading and `channel_edge` piece; spec for each definition, plus the shared piece invariants.
- [x] 1.3 Register the piece in the host, off unless `channel.enabled`; host spec: the piece votes at the low edge as a Thesis piece and is absent when off. The fusion rule is unchanged, so the second-family requirement and the side-share block hold by construction.
- [x] 1.4 `entry-flow::channel_plan`: channel levels in `Around` (rebound, breakout to the outer channel, edge giving way), with spec; `structure` places them unchanged.
- [x] 1.5 `entry-flow::chain`: entry-leg rule, and the plan priced with that leg for Risk, with spec.
- [x] 1.6 `entry-flow::chain::resting`: limit at the touch, fill through it by a tick, Entry Risk at the fill, cancel at rest time or new book generation, busy while resting, with spec. The port is unchanged.
- [x] 1.7 `flow-report`: split by entry leg and by rebound, against the clock control.
- [x] 1.7b Rebounds: no fixed ratio; `channel.min_net_target_quote` floor, own history cohort for Entry Risk's `NetUtility`, with spec.
- [ ] 1.8 Measurement run; report the validation gate.
