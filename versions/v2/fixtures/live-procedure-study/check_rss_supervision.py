"""NEW actual-controller proofs; owned temp files and fake OS processes only."""
import contextlib
import importlib.util
import io
import json
import pathlib
import tempfile
import unittest
from unittest.mock import patch
import rss_monitor as rss

p = pathlib.Path(__file__).with_name('control.py')
spec = importlib.util.spec_from_file_location('rss_control', p)
c = importlib.util.module_from_spec(spec); spec.loader.exec_module(c)

class Pipe(io.BytesIO):
    def fileno(self): return 99

class Process:
    pid = 22
    def __init__(self, data=b'11 100\n22 200\n', code=None):
        self.stdout = Pipe(data); self.code = code; self.kills = 0
    def poll(self): return self.code
    def kill(self): self.kills += 1; self.code = -9
    def wait(self, timeout):
        if self.code is None: raise c.subprocess.TimeoutExpired('fake-ps', timeout)
        return self.code

class SupervisionProof(unittest.TestCase):
    def execute(self, mode='recover'):
        with tempfile.TemporaryDirectory(prefix='unicorm-rss-supervision-') as folder:
            root = pathlib.Path(folder); (root/'study').mkdir()
            (root/'datasets').mkdir(); (root/'owned.sock').touch()
            data = c.SETTINGS.read_bytes(); (root/'settings.snapshot').write_bytes(data)
            config = dict(mode='study', protocol='adaptive-live-calendar-study-v3',
                          start_us=0, resource_policy='active-window-v1', socket=str(root/'owned.sock'),
                          settings_sha256=c.hashlib.sha256(data).hexdigest())
            (root/'run.json').write_text(json.dumps(config))
            (root/'study/status.json').write_text(json.dumps({'state':'Bootstrap', 'assessed_at_us':0}))
            if mode == 'settings': (root/'settings.snapshot').write_bytes(b'changed')
            if mode == 'heartbeat':
                (root/'study/status.json').write_text(json.dumps({'state':'Bootstrap', 'assessed_at_us':-31_000_000}))
            service = Process(code=7 if mode=='exit' else None)
            slow = Process()
            if mode == 'cleanup':
                def denied(): raise PermissionError('probe cleanup denied')
                slow.kill = denied
            probes = []
            clock = [0.]
            if mode == 'startup': (root/'owned.sock').unlink()
            if mode == 'handoff':
                (root/'study/status.json').write_text(json.dumps({'state':'ACCEPTED_HANDOFF','assessed_at_us':0}))
            def popen(cmd, **kwargs):
                if cmd[0] != 'ps':
                    if mode == 'spawnlate': clock[0] = 31.
                    return service
                probe = slow if mode in ['recover','cleanup'] and not probes else Process(code=0, data=b'11 100\n22 524289\n' if mode=='excess' else b'11 100\n22 200\n')
                probes.append(probe)
                return probe
            def sleep(seconds):
                clock[0] += seconds
                if mode == 'startup' and clock[0] > 31: (root/'owned.sock').touch()
                if clock[0] >= (1 if mode=='cleanup' else 7): (root/'stop-requested').touch()
            with contextlib.ExitStack() as stack:
                for obj, name, value in [
                    (c.subprocess,'Popen',popen),
                    (c.subprocess,'run',unittest.mock.Mock(side_effect=c.subprocess.TimeoutExpired('ps',2))),
                    (c.os,'getpid',lambda:11), (c.os,'set_blocking',lambda *args:None),
                    (c.signal,'signal',lambda *args:None),
                    (c.time,'monotonic',lambda:clock[0]),(c.time,'time',lambda:-clock[0] if mode=='startup' else clock[0]),
                    (c.time,'time_ns',lambda:int(clock[0]*1e9)),(c.time,'sleep',sleep),
                    (c,'request',lambda *args:b'OK\n'),(c,'retire',lambda p:setattr(p,'code',0))]:
                    stack.enter_context(patch.object(obj,name,value))
                if mode == 'handoff':
                    def slow_io(_):
                        clock[0] = 31.
                        (root/'study/status.json').write_text(json.dumps({'state':'ACCEPTED_HANDOFF','assessed_at_us':31_000_000}))
                        return 0
                    stack.enter_context(patch.object(c,'payload_size',slow_io))
                if mode=='disk': stack.enter_context(patch.object(c,'payload_size',return_value=16*1024**2+1))
                stack.enter_context(contextlib.redirect_stdout(io.StringIO()))
                c.supervise(root)
            result = json.loads((root/'result.json').read_text())
            return result, probes

    def test_rss_controller_survives_timeout_until_real_operator_stop(self):
        result, probes = self.execute()
        self.assertEqual(result['outcome'], 'OPERATOR_INTERRUPTION')
        self.assertEqual(result['rss_observation']['timeouts'], 1)
        self.assertGreaterEqual(result['rss_observation']['completed'], 1)
        self.assertLessEqual(len(probes), 3)
        self.assertFalse(result['predictive_admission'])
        inventory = c.source_inventory()
        for name in ['rss_monitor.py','check_rss_monitor.py','check_rss_supervision.py']:
            self.assertTrue(any(k.endswith('/'+name) for k in inventory), name)
        self.assertIn('versions/v2/contracts/manifests/rss-supervision.md', inventory)

    def test_rss_controller_actual_service_exit_remains_immediate(self):
        result, probes = self.execute('exit')
        self.assertEqual(result['outcome'], 'SERVICE_EXIT')
        self.assertEqual(probes, [])

    def test_rss_pending_probe_does_not_disable_other_terminal_guards(self):
        for mode, reason in [('heartbeat','STUDY_HEARTBEAT_EXPIRED'),
                             ('disk','DISK_LIMIT'),('settings','SETTINGS_FILE_CHANGED')]:
            with self.subTest(mode=mode):
                result, _ = self.execute(mode)
                self.assertEqual(result['outcome'], reason)
                self.assertFalse(result['predictive_admission'])

    def test_rss_controller_confirmed_memory_excess_is_still_terminal(self):
        result, _ = self.execute('excess')
        self.assertEqual(result['outcome'], 'RSS_LIMIT_service')
        self.assertFalse(result['predictive_admission'])

class CleanupControllerProof(unittest.TestCase):
    def test_probe_cleanup_error_cannot_skip_owned_service_retirement(self):
        result, _ = SupervisionProof().execute('cleanup')
        self.assertEqual(result['outcome'], 'OPERATOR_INTERRUPTION')
        self.assertTrue(result['service_stopped'])
        self.assertTrue(result['rss_observation']['cleanup_pending'])
        self.assertFalse(result['predictive_admission'])

class DeadlineControllerProof(unittest.TestCase):
    def test_startup_has_monotonic_deadline_even_if_wall_clock_moves_back_or_spawn_is_late(self):
        for mode in ['startup', 'spawnlate']:
            with self.subTest(mode=mode):
                result, _ = SupervisionProof().execute(mode)
                self.assertEqual(result['outcome'], 'STARTUP_TIMEOUT')
                self.assertTrue(result['service_stopped'])
                self.assertGreaterEqual(result['elapsed_seconds'], 30.)

    def test_slow_io_cannot_accept_handoff_after_rss_authority_expired(self):
        result, _ = SupervisionProof().execute('handoff')
        self.assertEqual(result['outcome'], 'RSS_UNVERIFIED_30S')
        self.assertFalse(result['predictive_admission'])
        self.assertTrue(result['service_stopped'])

if __name__ == '__main__': unittest.main()
