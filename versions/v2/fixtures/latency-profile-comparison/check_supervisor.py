"""New finite orchestration checks; mocked children, no market or socket."""
import json,tempfile,unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import build,supervise

class SupervisorContract(unittest.TestCase):
    def test_main_executes_both_profiles_once_without_real_children(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);settings=root/'settings';settings.write_bytes(b'fixed')
            result=SimpleNamespace(returncode=0,stdout=json.dumps({'semantic':{'events':4097}}),stderr='')
            with patch.object(supervise,'OUT',root),patch.object(supervise,'SETTINGS',settings),patch.object(supervise,'RUN',root/'run'),patch.object(supervise,'verify_binding'),patch.object(supervise.subprocess,'run',return_value=result) as execute,patch.object(supervise.subprocess,'check_output',return_value='fixed-head'),patch.object(supervise,'observe',return_value='COMPLETED') as observe:
                supervise.main()
                self.assertEqual(execute.call_count,2)
                self.assertEqual([c.args[0] for c in observe.call_args_list],['debug','release'])
                with self.assertRaises(FileExistsError):supervise.main()
                self.assertTrue(json.loads((root/'cleanup.json').read_text())['owned_runtime_removed'])
    def test_source_or_binary_change_is_rejected_before_launch(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            (root/'source-binding.json').write_text(json.dumps({'sources':{'x':'expected'},'binary_sha256':{}}))
            with patch.object(build,'OUT',root),patch.object(build,'source_inventory',return_value={'x':'changed'}):
                with self.assertRaisesRegex(RuntimeError,'SOURCE_CHANGED'):build.verify_binding()

if __name__=='__main__':unittest.main()
