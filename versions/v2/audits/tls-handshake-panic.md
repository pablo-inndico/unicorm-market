# Stalled TLS handshake panicked the depth worker (2026-12-08)

## Evidence

The resilience capture `study-1796741948216402000` is still running and was
not touched. Its `service.log` shows the panic below twice, within the first
1 h 45 min:

    thread 'v2-market-data-binance-Public' panicked at .../tungstenite-0.24.0/src/tls.rs:61:33:
    Bug: TLS handshake not blocked

The run recovered without an outage episode. The exited worker was replaced
(R1, 9cea339): `loss_epoch` went to 2 and `producer_loss_changed` to 2, and no
outage episode was censored.

## Cause

`connect_bounded` (ba33376) sets read and write timeouts on the TCP stream
before the TLS handshake. macOS and Linux both report an expired socket
timeout as `WouldBlock`. native-tls passes that on as a non-blocking handshake
interruption, and tungstenite 0.24's native-tls `wrap_stream` panics on it
instead of returning an error. So any handshake that took longer than the
5 s bound killed the thread when it should have produced a transport loss.

## Repair

`futures_transport::BoundedStream` wraps the TCP stream and maps `WouldBlock`
to `TimedOut` on read, write and flush. The handshake then fails as an
ordinary TLS error, which `connect_bounded` already maps to a `transport`
failure. After the handshake, an expired idle bound also surfaces as
`TimedOut`; the reader treats every I/O error the same way, so stream behavior
does not change. `set_stream_read_timeout` reaches the wrapped stream.

Not changed: endpoints, TLS backend, bounds, Settings and the REST client
guard.

The RPI route passes an explicit connector and already bounds its handshake
with its own watchdog, so it was left as it is.

## Tests

- New: `a_stalled_tls_handshake_fails_as_a_transport_loss_without_panicking`.
  It runs a `wss://` connection against a mute local TCP peer with a 300 ms
  bound.
  - RED reproduced the exact production panic (`tls-red.log`).
  - GREEN: the connection returns a failure, with no panic, in under 3 s
    (`tls-green.log`).
- `v2-market-data-binance`: 282 pass. The only failure is the known
  timing-sensitive `blocked_preselected_address_never_attempts_second_resolved_address`.
- `v2-runtime-service` builds. Clippy and rustfmt report nothing on the
  touched files.

The running capture keeps its own binary. This fix applies only to the next
build.
