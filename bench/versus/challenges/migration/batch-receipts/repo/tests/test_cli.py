"""File import and checkpoint behavior expected by the operations desk."""
import csv
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


class FileImport(unittest.TestCase):
    def test_csv_json_receipts_and_retry(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            state, source, output = (root / name for name in ('state.json','batch.csv','receipts.json'))
            state.write_text(json.dumps({'customers': {'shop': 25}, 'invoices': {}}))
            source.write_text('key,customer,invoice,subtotal,rate_bps\nr1,shop,I-1,0.50,1000\nr2,missing,I-2,1.00,0\n')
            command = [sys.executable, '-m', 'receipts', 'import', '--state', str(state), '--input', str(source), '--input-format', 'csv', '--output', str(output), '--output-format', 'json']
            subprocess.run(command, check=True, capture_output=True, text=True)
            receipts = json.loads(output.read_text())
            self.assertEqual([x['status'] for x in receipts], ['accepted', 'rejected'])
            self.assertEqual((receipts[0]['gross_cents'], receipts[0]['credit_cents'], receipts[0]['due_cents']), (55,25,30))
            checkpoint = state.read_text()
            command[-1] = 'csv'
            subprocess.run(command, check=True, capture_output=True, text=True)
            retries = list(csv.DictReader(io.StringIO(output.read_text())))
            self.assertEqual([r['status'] for r in retries], ['duplicate', 'duplicate'])
            self.assertEqual(state.read_text(), checkpoint)
