"""Black-box checkpoint import safety and legacy/v2 compatibility."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class CheckpointCLI(unittest.TestCase):
    def test_import_validation_is_atomic(self):
        good = {'customer': 'a', 'gross_cents': 7, 'credit_cents': 2, 'due_cents': 5}
        invalid = [None, [], {}, {**good, 'customer': 'unknown'},
                   {**good, 'gross_cents': -1}, {**good, 'credit_cents': True},
                   {**good, 'due_cents': '5'}, {**good, 'due_cents': 4}]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            state, source, output = (root / n for n in ('state.json', 'rows.json', 'out.json'))
            source.write_text(json.dumps([{'key': 'new-key', 'customer': 'a', 'invoice': 'new',
                                           'subtotal': '1.00', 'rate_bps': '0'}]))
            command = [sys.executable, '-m', 'receipts', 'import', '--state', str(state),
                       '--input', str(source), '--input-format', 'json', '--output', str(output),
                       '--output-format', 'json']
            for version in (1, 2):
                for record in invalid:
                    with self.subTest(version=version, record=record):
                        data = {'customers': {'a': 100}, 'invoices': {'old': record}}
                        if version == 2:
                            data.update(version=2, receipts={}, events=[])
                        original = (json.dumps(data, indent=2) + '\n').encode()
                        state.write_bytes(original)
                        result = subprocess.run(command, capture_output=True)
                        self.assertNotEqual(result.returncode, 0)
                        self.assertEqual(state.read_bytes(), original)
                        self.assertFalse(output.exists())
                data = {'customers': {'a': 100}, 'invoices': {'old': good}}
                if version == 2:
                    data.update(version=2, receipts={}, events=[])
                state.write_text(json.dumps(data))
                subprocess.run(command, capture_output=True, check=True)
                self.assertEqual(json.loads(output.read_text())[0]['status'], 'accepted')
                saved = json.loads(state.read_text())
                self.assertEqual(saved['invoices']['old'], good)
                self.assertIn('new', saved['invoices'])
                output.unlink()
