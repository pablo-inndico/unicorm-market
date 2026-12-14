"""NEW calendar-v3 dispatch tests. No launch, socket or empirical evaluation."""
import importlib.util, pathlib, unittest
from unittest.mock import patch
p = pathlib.Path(__file__).with_name('control.py')
spec = importlib.util.spec_from_file_location('calendar_control', p)
c = importlib.util.module_from_spec(spec)
spec.loader.exec_module(c)
V3 = 'adaptive-live-calendar-study-v3'

class CalendarControl(unittest.TestCase):
    def test_calendar_v3_explicit_selection_preserves_legacy_defaults(self):
        self.assertEqual(c.select_protocol('study', False, False), 'adaptive-live-clock-study-v1')
        self.assertEqual(c.select_protocol('study', True, False), 'adaptive-live-clock-sampled-study-v2')
        self.assertEqual(c.select_protocol('study', False, True), V3)

    def test_calendar_v3_invalid_flags_fail_before_any_side_effect(self):
        with patch.object(c.subprocess, 'Popen', side_effect=AssertionError('NO_LAUNCH')), \
                patch.object(c, 'request', side_effect=AssertionError('NO_SOCKET')):
            for mode, sampled, calendar in [('study', True, True), ('readiness', False, True), ('readiness', True, False)]:
                with self.assertRaises(ValueError):
                    c.select_protocol(mode, sampled, calendar)

    def test_calendar_v3_keeps_deadline_and_settings_environment(self):
        config = dict(mode='study', protocol=V3, start_us=123, resource_policy='active-window-v1')
        self.assertEqual(c.execution_limit(config), 112*3600+30)
        env = c.study_environment(config, pathlib.Path('/tmp/owned'), pathlib.Path('/tmp/owned/study'), '/tmp/owned.sock')
        self.assertEqual(env['V2_LIVE_STUDY_PROTOCOL'], V3)
        self.assertEqual(env['V2_SETTINGS_PATH'], '/tmp/owned/settings.snapshot')
        self.assertEqual(env['V2_MARKET_LIVE'], '0')
        self.assertEqual(env['V2_EVIDENCE_RESOURCE_POLICY'], 'active-window-v1')

    def test_calendar_v3_source_inventory_pins_method_and_manifest(self):
        inventory = c.source_inventory()
        for name in ['versions/v2/contracts/manifests/calendar-procedure-study-v3.md',
                     'versions/v2/theory/calendar-dependence.md',
                     'versions/v2/fixtures/live-procedure-study/check_calendar_control.py']:
            self.assertTrue(name in inventory, name)

if __name__ == '__main__':
    unittest.main()
