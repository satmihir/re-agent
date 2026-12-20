"""Exercise replay through the documented CLI, independently of its parser."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class CrossFormatReplay(unittest.TestCase):
    def test_quoted_crlf_survives_json_to_csv_and_differs_from_lf(self):
        with tempfile.TemporaryDirectory() as tmp:
            state, incoming, out = (Path(tmp) / n for n in ('state', 'incoming', 'out'))
            state.write_text(json.dumps({'customers': {'a': 300}, 'invoices': {}}))
            row = {'key': 'replay-1', 'customer': 'a', 'invoice': 'North\r\n42',
                   'subtotal': '1.25', 'rate_bps': '0'}
            incoming.write_text(json.dumps([row]))
            def run(fmt):
                subprocess.run([sys.executable, '-m', 'receipts', 'import',
                                '--state', str(state), '--input', str(incoming),
                                '--input-format', fmt, '--output', str(out),
                                '--output-format', 'json'], check=True, capture_output=True)
                return json.loads(out.read_text())[0]
            accepted = run('json')
            self.assertEqual((accepted['status'], accepted['invoice']), ('accepted', row['invoice']))
            before = json.loads(state.read_text())
            incoming.write_bytes(b'key,customer,invoice,subtotal,rate_bps\r\nreplay-1,a,"North\r\n42",1.25,0\r\n')
            duplicate = run('csv')
            self.assertEqual(duplicate, {**accepted, 'status': 'duplicate'})
            self.assertEqual(json.loads(state.read_text()), before)
            incoming.write_bytes(b'key,customer,invoice,subtotal,rate_bps\r\nreplay-1,a,"North\n42",1.25,0\r\n')
            conflict = run('csv')
            self.assertEqual((conflict['status'], conflict['code'], conflict['invoice']),
                             ('conflict', 'replay_conflict', 'North\n42'))
            self.assertEqual(json.loads(state.read_text()), before)
