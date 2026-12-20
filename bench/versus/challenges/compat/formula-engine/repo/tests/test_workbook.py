import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from sheet import Workbook


class WorkbookTests(unittest.TestCase):
    def test_invalidation_through_chain_and_range(self):
        book = Workbook()
        book.set('A1', 1)
        book.set('A2', 2)
        book.set('B1', '=SUM(A1:A2)')
        book.set('C1', '=B1*2')
        self.assertEqual(book.get('C1'), 6)
        book.set('A2', 9)
        self.assertEqual(book.get('C1'), 20)
        book.set('B1', '=A1+10')
        self.assertEqual(book.get('C1'), 22)

    def test_cycle_and_recovery(self):
        book = Workbook()
        book.set('A1', '=B1+1')
        book.set('B1', '=A1+1')
        book.set('C1', '=SUM(A1:B1)')
        self.assertEqual(book.get('C1'), '#CYCLE!')
        book.set('B1', 2)
        self.assertEqual(book.get('C1'), 5)

    def test_copy_mixed_relative_refs_and_strings(self):
        book = Workbook()
        for address, value in {'A1': 1, 'B1': 10, 'A2': 100, 'B2': 1000}.items():
            book.set(address, value)
        book.set('C3', '=A1+$A1+A$1+$A$1')
        book.copy('C3', 'D4')
        self.assertEqual(book.get('D4'), 1111)
        book.set('C5', '=IF(1,"A1",B1)')
        book.copy('C5', 'D6')
        self.assertEqual(book.get('D6'), 'A1')
        book.set('C7', '=SUM(A1:B1)')
        book.copy('C7', 'C8')
        self.assertEqual(book.get('C8'), 1100)

    def test_bad_copy_is_atomic(self):
        book = Workbook()
        book.set('B2', '=A1')
        book.set('A1', 17)
        with self.assertRaises(ValueError):
            book.copy('B2', 'A1')
        self.assertEqual(book.get('A1'), 17)

    def test_cli_round_trip_and_invalid_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'input.json'
            path.write_text(json.dumps({'A1': 2, 'B1': '=A1*3', 'C1': '=1/0'}))
            proc = subprocess.run([sys.executable, '-m', 'sheet.cli', str(path)], capture_output=True, text=True)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertEqual(json.loads(proc.stdout), {'A1': 2, 'B1': 6, 'C1': '#DIV/0!'})
            path.write_text('[]')
            proc = subprocess.run([sys.executable, '-m', 'sheet.cli', str(path)], capture_output=True, text=True)
            self.assertNotEqual(proc.returncode, 0)
            self.assertEqual(proc.stdout, '')
