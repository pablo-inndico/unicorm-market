"""New finite supervisor contract checks; never launch market acquisition."""
import importlib.util,pathlib,tempfile,unittest
spec=importlib.util.spec_from_file_location('pilot_supervisor',pathlib.Path(__file__).parents[1]/'supervise.py')
module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
class Scope(unittest.TestCase):
    def test_an_unfinished_attempt_also_prevents_a_second_start(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-pilot-marker-') as d:
            root=pathlib.Path(d);module.claim_attempt(root)
            with self.assertRaises(FileExistsError):module.claim_attempt(root)
    def test_shutdown_and_slow_polling_fit_inside_the_absolute_cap(self):
        started=100.;cutoff=module.work_deadline(started)
        self.assertLessEqual(cutoff+2*5+2+1,started+960)
if __name__=='__main__':unittest.main()
