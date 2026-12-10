"""Bounded external RSS observation; no runtime/domain state or Settings copies."""
import math
import os
import subprocess

POLICY = 'rss-observer-v1'
PROBE_SECONDS = 2.
UNVERIFIED_SECONDS = 30.
RETRY_SECONDS = 1.
MAX_OUTPUT_BYTES = 4096
LIMITS = {'service': 512*1024**2, 'supervisor': 64*1024**2}


def _spawn(pids):
    return subprocess.Popen(['ps', '-o', 'pid=,rss=', '-p', ','.join(map(str, pids))],
                            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, bufsize=0)


class RssMonitor:
    """One owned probe; full-sample freshness uses probe start, never retry time."""
    def __init__(self, supervisor, service, started, spawn=None):
        if supervisor == service or min(supervisor, service) <= 0 or not math.isfinite(started):
            raise ValueError('RSS_INVALID_SCOPE')
        self.pids = {supervisor: 'supervisor', service: 'service'}
        self.spawn = spawn or _spawn
        self.native = spawn is None
        self.started = self.previous = started
        self.last_complete = None
        self.next_attempt = started
        self.probe = None
        self.probe_started = started
        self.killed = self.closed = False
        self.peaks = {}
        self.attempts = self.completed = self.timeouts = self.failures = 0
        self.last_error = None
        self.cleanup_pending = False
        self.output = b''
        self.eof = False
        self.pipe_ready = False

    def _guard(self, now):
        if not math.isfinite(now) or now < self.previous:
            raise RuntimeError('RSS_CLOCK_REVERSED')
        self.previous = now
        anchor = self.started if self.last_complete is None else self.last_complete
        if now-anchor >= UNVERIFIED_SECONDS:
            raise RuntimeError('RSS_UNVERIFIED_30S')

    def _failed(self, now, reason):
        self.failures += 1
        self.last_error = reason
        self.next_attempt = now+RETRY_SECONDS

    def _kill(self):
        if not self.killed:
            self.killed = True
            try: self.probe.kill()
            except ProcessLookupError: pass

    def _release(self):
        self.probe.stdout.close()
        self.probe = None

    def _parse(self, data, complete_output):
        if data is None:
            return False
        rows = {}
        valid = complete_output and len(data) <= MAX_OUTPUT_BYTES and data.endswith(b'\n')
        for line in data.splitlines(keepends=True):
            try:
                if not line.endswith(b'\n'): raise ValueError()
                parts = line.split()
                if len(parts) != 2 or not all(p.isdigit() for p in parts): raise ValueError()
                pid, kib = map(int, parts)
                if pid not in self.pids or kib <= 0: raise ValueError()
            except ValueError:
                valid = False
                continue
            name = self.pids[pid]
            size = kib*1024
            self.peaks[name] = max(self.peaks.get(name, 0), size)
            if size > LIMITS[name]: raise RuntimeError('RSS_LIMIT_'+name)
            if pid in rows: valid = False
            rows[pid] = size
        return valid and set(rows) == set(self.pids)

    def _drain(self):
        """At most two nonblocking reads; retain at most4097 bytes per probe."""
        if not self.pipe_ready: return False
        if self.eof: return True
        try:
            for _ in range(2):
                left = MAX_OUTPUT_BYTES+1-len(self.output)
                if left <= 0: break
                chunk = self.probe.stdout.read(left)
                if chunk is None: break
                if chunk == b'':
                    self.eof = True
                    break
                self.output += chunk
        except OSError:
            return False
        return True

    def check_authority(self, now):
        """Revalidate the monotonic observation deadline after external work."""
        self._guard(now)

    def poll(self, now):
        """One nonwaiting turn. Expired authority and confirmed excess are terminal."""
        if self.closed: raise RuntimeError('RSS_MONITOR_CLOSED')
        clock = now if callable(now) else lambda: now
        now = clock()
        self._guard(now)
        if self.probe is not None:
            code = self.probe.poll()
            readable = self._drain()
            now = clock()
            self._guard(now)
            valid = self._parse(self.output, self.eof and readable)
            now = clock()
            self._guard(now)
            if not self.killed and len(self.output) > MAX_OUTPUT_BYTES:
                self._failed(now, 'RSS_OUTPUT_LIMIT')
                self._kill()
            if not self.killed and now-self.probe_started >= PROBE_SECONDS:
                self.timeouts += 1
                self._failed(now, 'RSS_PROBE_TIMEOUT')
                self._kill()
            if code is not None:
                if not self.killed:
                    if code == 0 and valid:
                        self.last_complete = self.probe_started
                        self.completed += 1
                        self.last_error = None
                        self.next_attempt = now+RETRY_SECONDS
                    else:
                        self._failed(now, 'RSS_INVALID_SAMPLE')
                self._release()
            return
        if now < self.next_attempt: return
        self.attempts += 1
        self.probe_started = now
        self.killed = False
        self.output = b''
        self.eof = False
        self.pipe_ready = not self.native
        try:
            self.probe = self.spawn(tuple(self.pids))
            if self.native:
                os.set_blocking(self.probe.stdout.fileno(), False)
                self.pipe_ready = True
        except OSError:
            self._failed(now, 'RSS_PROBE_START_OR_PIPE')
            if self.probe is not None: self._kill()

    def snapshot(self, now):
        """Constant-size telemetry; absent measurements remain explicitly absent."""
        anchor = self.started if self.last_complete is None else self.last_complete
        health = 'UNVERIFIED' if self.last_complete is None else 'DEGRADED' if self.last_error else 'VERIFIED'
        if now-anchor >= UNVERIFIED_SECONDS: health = 'EXPIRED'
        return dict(policy=POLICY, health=health, attempts=self.attempts,
                    completed=self.completed, timeouts=self.timeouts, failures=self.failures,
                    last_error=self.last_error, last_complete_probe_started=self.last_complete,
                    age_seconds=now-anchor, probe_pending=self.probe is not None,
                    buffered_probe_bytes=len(self.output),
                    pipe_quarantined=self.probe is not None and not self.pipe_ready,
                    cleanup_pending=self.cleanup_pending, probe_seconds=PROBE_SECONDS,
                    max_unverified_seconds=UNVERIFIED_SECONDS)

    def close(self):
        """Kill once; shutdown-only reap has a fixed0.1s bound, with no replacement."""
        if self.closed: return
        self.closed = True
        if self.probe is not None:
            try:
                if self.probe.poll() is None: self._kill()
                self.probe.wait(timeout=.1)
            except (OSError, subprocess.TimeoutExpired):
                self.cleanup_pending = True
            finally:
                try: self.probe.stdout.close()
                except OSError: self.cleanup_pending = True
                self.probe = None
