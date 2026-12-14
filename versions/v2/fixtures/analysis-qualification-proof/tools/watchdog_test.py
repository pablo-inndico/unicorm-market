"""New process guard proofs only; never execute accepted Rust test bodies."""
import sys
import unittest
from bounded_run import run_owned


class WatchdogTests(unittest.TestCase):
    def test_success_preserves_output_and_status(self):
        result = run_owned([sys.executable, "-c", "print('ready')"], 0.5)
        self.assertFalse(result["timed_out"])
        self.assertEqual(result["returncode"], 0)
        self.assertEqual(result["output"].strip(), "ready")

    def test_blocked_owned_process_is_killed_and_reaped(self):
        result = run_owned(
            [sys.executable, "-c", "import os; r,w=os.pipe(); os.read(r,1)"],
            0.1,
        )
        self.assertTrue(result["timed_out"])
        self.assertLess(result["returncode"], 0)
        self.assertLess(result["elapsed_us"], 1_000_000)


if __name__ == "__main__":
    unittest.main()
