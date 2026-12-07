"""NEW finite RSS regression proofs; fake clocks/processes, no network or sleeps."""
import io, subprocess, unittest
from unittest.mock import patch
import rss_monitor as rss

class Probe:
    def __init__(self, output=b'11 100\n22 200\n', code=None):
        self.stdout = io.BytesIO(output)
        self.code = code
        self.kills = 0
    def poll(self): return self.code
    def kill(self): self.kills += 1
    def wait(self, timeout):
        if self.code is None: raise subprocess.TimeoutExpired('fake-ps', timeout)
        return self.code

class CausalProof(unittest.TestCase):
    def test_rss_timeout_recovers_without_stopping_or_waiting_for_the_probe(self):
        slow, good = Probe(), Probe(code=0)
        started = []
        def spawn(pids):
            p = [slow, good][len(started)]
            started.append(p)
            return p
        monitor = rss.RssMonitor(11, 22, 0., spawn=spawn)
        with patch.object(rss.subprocess, 'run', side_effect=subprocess.TimeoutExpired('ps', 2)):
            monitor.poll(0.)
            monitor.poll(2.)
            self.assertEqual(slow.kills, 1)
            slow.code = -9
            monitor.poll(2.1)
            monitor.poll(3.)
            monitor.poll(3.1)
        self.assertEqual(len(started), 2)
        self.assertEqual(monitor.peaks, {'supervisor': 100*1024, 'service': 200*1024})
        self.assertEqual(monitor.snapshot(3.1)['completed'], 1)
        self.assertEqual(monitor.snapshot(3.1)['timeouts'], 1)

class LimitsProof(unittest.TestCase):
    def monitor(self, probe):
        return rss.RssMonitor(11, 22, 0., spawn=lambda _: probe)

    def test_exact_initial_deadline_is_never_renewed_by_retries(self):
        m = rss.RssMonitor(11, 22, 0., spawn=lambda _: Probe(code=1))
        m.poll(0.); m.poll(1.); m.poll(2.); m.poll(3.)
        self.assertIsNone(m.last_complete)
        with self.assertRaisesRegex(RuntimeError, 'RSS_UNVERIFIED_30S'): m.poll(30.)
        m.close()


    def test_late_completed_samples_cannot_revive_either_deadline(self):
        for now in [2., 30.]:
            m = self.monitor(Probe(code=0)); m.poll(0.)
            if now == 30.:
                with self.assertRaisesRegex(RuntimeError, 'RSS_UNVERIFIED_30S'): m.poll(now)
            else: m.poll(now)
            self.assertIsNone(m.last_complete)
            self.assertEqual(m.completed, 0)
            m.close()

    def test_complete_sample_freshness_uses_probe_start_and_expires_at_boundary(self):
        m = self.monitor(Probe(code=0)); m.poll(0.); m.poll(1.)
        self.assertEqual(m.snapshot(1.)['age_seconds'], 1.)
        m.poll(29.)
        with self.assertRaisesRegex(RuntimeError, 'RSS_UNVERIFIED_30S'): m.poll(30.)
        self.assertEqual(m.completed, 1)
        m.close()

    def test_bad_or_incomplete_samples_never_renew_full_measurement_authority(self):
        bad = [b'', b'11 1\n', b'11 1\n11 2\n22 3\n', b'11 1\n33 3\n',
               b'11 0\n22 1\n', b'11 nan\n22 1\n', b'11 1\n22 1', b'x'*4097]
        for data in bad:
            with self.subTest(data=data[:30]):
                m = self.monitor(Probe(data, code=0)); m.poll(0.); m.poll(.1)
                self.assertEqual(m.completed, 0)
                self.assertIsNone(m.last_complete)
                self.assertEqual(m.snapshot(.1)['health'], 'UNVERIFIED')
                m.close()

    def test_confirmed_excess_stops_even_with_the_other_owned_pid_missing(self):
        for pid, name in [(11, 'supervisor'), (22, 'service')]:
            for code in [0, 1]:
                with self.subTest(name=name, code=code):
                    data = f'{pid} {rss.LIMITS[name]//1024+1}\n'.encode()
                    m = self.monitor(Probe(data, code=code)); m.poll(0.)
                    with self.assertRaisesRegex(RuntimeError, 'RSS_LIMIT_'+name): m.poll(.1)
                    m.close()

    def test_kill_is_not_reap_and_never_accumulates_probes(self):
        p = Probe(); calls = []
        m = rss.RssMonitor(11, 22, 0., spawn=lambda ids: calls.append(ids) or p)
        for t in [0., 2., 3., 10., 29.]: m.poll(t)
        self.assertEqual(len(calls), 1)
        self.assertEqual(p.kills, 1)
        m.close(); m.close()
        self.assertTrue(p.stdout.closed)
        self.assertEqual(p.kills, 1)
        self.assertTrue(m.snapshot(29.)['cleanup_pending'])

    def test_clock_failure_and_closed_monitor_are_explicit(self):
        for now in [-1., float('nan')]:
            m = self.monitor(Probe())
            with self.assertRaisesRegex(RuntimeError, 'RSS_CLOCK_REVERSED'): m.poll(now)
            m.close()
        with self.assertRaisesRegex(RuntimeError, 'RSS_MONITOR_CLOSED'): m.poll(0.)

    def test_partial_failure_retains_verified_peaks_without_resetting_freshness(self):
        ps = iter([Probe(code=0), Probe(b'11 1\n', code=0)])
        m = rss.RssMonitor(11, 22, 0., spawn=lambda _: next(ps))
        for t in [0., .1, 1.1, 1.2]: m.poll(t)
        self.assertEqual(m.last_complete, 0.)
        self.assertEqual(m.completed, 1)
        self.assertEqual(m.peaks['service'], 200*1024)
        self.assertEqual(m.snapshot(1.2)['health'], 'DEGRADED')
        m.close()

    def test_spawn_failure_is_bounded_unverified_state_with_no_invented_zero(self):
        calls = []
        def failed(_):
            calls.append(1)
            raise OSError('temporary spawn failure')
        m = rss.RssMonitor(11, 22, 0., spawn=failed)
        for t in [0., .5, 1.]: m.poll(t)
        self.assertEqual(len(calls), 2)
        self.assertEqual(m.peaks, {})
        self.assertIsNone(m.last_complete)
        with self.assertRaisesRegex(RuntimeError, 'RSS_UNVERIFIED_30S'): m.poll(30.)
        m.close()

class CleanupProof(unittest.TestCase):
    def test_probe_cleanup_failure_cannot_escape_and_skip_service_shutdown(self):
        class UnreadableProcess(Probe):
            def kill(self):
                self.kills += 1
                raise PermissionError('probe cleanup denied')
        p = UnreadableProcess()
        m = rss.RssMonitor(11, 22, 0., spawn=lambda _: p)
        m.poll(0.)
        m.close()
        self.assertTrue(m.closed)
        self.assertTrue(m.snapshot(0.)['cleanup_pending'])
        self.assertTrue(p.stdout.closed)

class PendingAndDeadlineProof(unittest.TestCase):
    def test_pending_complete_owned_row_enforces_limit_before_process_exit(self):
        for pid, name in [(11, 'supervisor'), (22, 'service')]:
            data = f'{pid} {rss.LIMITS[name]//1024+1}\n'.encode()
            p = Probe(data)
            m = rss.RssMonitor(11, 22, 0., spawn=lambda _: p)
            m.poll(0.)
            with self.assertRaisesRegex(RuntimeError, 'RSS_LIMIT_'+name): m.poll(.1)
            m.close()

    def test_clock_is_rechecked_after_output_read_before_measurement_commit(self):
        for late in [2., 30.]:
            clock = [.1]
            class SlowRead(io.BytesIO):
                def read(self, size):
                    clock[0] = late
                    return super().read(size)
            p = Probe(code=0); p.stdout = SlowRead(b'11 1\n22 1\n')
            m = rss.RssMonitor(11, 22, 0., spawn=lambda _: p)
            m.poll(0.)
            if late == 30.:
                with self.assertRaisesRegex(RuntimeError, 'RSS_UNVERIFIED_30S'):
                    m.poll(lambda: clock[0])
            else: m.poll(lambda: clock[0])
            self.assertEqual(m.completed, 0)
            self.assertIsNone(m.last_complete)
            m.close()

class ReadFailureProof(unittest.TestCase):
    def test_failed_nonblocking_setup_quarantines_pipe_until_child_is_reaped(self):
        class UnsafePipe(io.BytesIO):
            reads = 0
            def fileno(self): return 99
            def read(self, size):
                self.reads += 1
                raise AssertionError('quarantined blocking pipe must never be read')
        p = Probe(); p.stdout = UnsafePipe()
        with patch.object(rss.subprocess, 'Popen', return_value=p), \
                patch.object(rss.os, 'set_blocking', side_effect=OSError('setup failed')):
            m = rss.RssMonitor(11, 22, 0.)
            m.poll(0.); m.poll(.1); m.poll(2.)
            self.assertEqual(p.stdout.reads, 0)
            self.assertEqual(p.kills, 1)
            self.assertTrue(m.snapshot(2.)['probe_pending'])
            m.close()

    def test_complete_buffered_excess_row_is_checked_even_if_followup_read_fails(self):
        class PartialRead(io.BytesIO):
            calls = 0
            def read(self, size):
                self.calls += 1
                if self.calls == 2: raise OSError('followup read failed')
                return super().read(size)
        p = Probe(); p.stdout = PartialRead(b'22 524289\n')
        m = rss.RssMonitor(11, 22, 0., spawn=lambda _: p)
        m.poll(0.)
        with self.assertRaisesRegex(RuntimeError, 'RSS_LIMIT_service'): m.poll(.1)
        self.assertIsNone(m.last_complete)
        m.close()

if __name__ == '__main__': unittest.main()
