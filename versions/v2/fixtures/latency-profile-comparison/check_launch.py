"""New regression: normal editor launch tasks must use the optimized profile."""
import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[4]
LABELS = {
    'V2: Start headless runtime service',
    'V2: Start live public market service',
    'V2: Attach operator console',
}


class LaunchProfile(unittest.TestCase):
    def test_vscode_operational_tasks_select_release(self):
        tasks = json.loads((ROOT / '.vscode/tasks.json').read_text())['tasks']
        selected = [t for t in tasks if t['label'] in LABELS]
        self.assertEqual(len(selected), 3)
        for task in selected:
            self.assertIn('cargo run --release --offline', task['command'])

    def test_zed_operational_tasks_select_release(self):
        tasks = json.loads((ROOT / '.zed/tasks.json').read_text())
        selected = [t for t in tasks if t['label'] in LABELS]
        self.assertEqual(len(selected), 3)
        for task in selected:
            invocation = task['command'] + ' ' + ' '.join(task.get('args', []))
            self.assertIn('--release', invocation)


if __name__ == '__main__':
    unittest.main()
