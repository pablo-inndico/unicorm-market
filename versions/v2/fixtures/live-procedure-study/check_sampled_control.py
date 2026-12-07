"""NEW sampled-protocol supervision checks; no sockets or empirical outcomes."""
import importlib.util,pathlib,unittest,os
from unittest.mock import patch
p=pathlib.Path(__file__).with_name('control.py')
spec=importlib.util.spec_from_file_location('sampled_control',p)
c=importlib.util.module_from_spec(spec);spec.loader.exec_module(c)
class SampledControl(unittest.TestCase):
    def config(self):
        return dict(mode='study',protocol='adaptive-live-clock-sampled-study-v2',start_us=123,resource_policy='active-window-v1')
    def test_sampled_stat_absolute_limit_includes_only_thirty_seconds_startup(self):
        self.assertEqual(c.execution_limit(self.config()),112*3600+30)
    def test_sampled_stat_actor_environment_is_explicit_and_excludes_old_qualifier(self):
        with patch.dict(os.environ,{'V2_C1_QUALIFICATION_DIR':'foreign','V2_LIVE_STUDY_PROTOCOL':'foreign'}):
            env=c.study_environment(self.config(),pathlib.Path('/tmp/owned'),pathlib.Path('/tmp/owned/study'),'/tmp/owned.sock')
        self.assertEqual(env['V2_LIVE_STUDY_PROTOCOL'],self.config()['protocol'])
        self.assertNotIn('V2_C1_QUALIFICATION_DIR',env)
        self.assertEqual(env['V2_SETTINGS_PATH'],'/tmp/owned/settings.snapshot')
        self.assertEqual(env['V2_EVIDENCE_RESOURCE_POLICY'],'active-window-v1')
    def test_sampled_stat_unknown_protocol_cannot_silently_launch_legacy_actor(self):
        config=self.config();config['protocol']='not-registered'
        with self.assertRaisesRegex(ValueError,'UNSUPPORTED_STUDY_PROTOCOL'):
            c.study_environment(config,pathlib.Path('/tmp/owned'),pathlib.Path('/tmp/owned/study'),'/tmp/owned.sock')
if __name__=='__main__':unittest.main()
