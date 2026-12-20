import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from sheet import Workbook


class IndependentContractTests(unittest.TestCase):
    def test_operator_and_lazy_error_order(self):
        book = Workbook()
        formulas = {
            'A1': '=30/3/2-4-1',
            'A2': '=IF(1=1,"a""b",unknown())',
            'A3': '=SUM(unknown(), 1/0)',
            'A4': '=IF(0, A4, -5)',
            'A5': '=SUM(1,MAX(2,3),MIN(9,4))',
        }
        for address, formula in formulas.items():
            book.set(address, formula)
        self.assertEqual([book.get(a) for a in formulas], [0, 'a"b', '#NAME?', -5, 8])

    def test_range_formula_recalc_and_cycle_recovery(self):
        book = Workbook()
        for address, value in [('A1', 1), ('B1', 2), ('A2', 3), ('B2', 4),
                               ('C1', '=SUM(B2:A1)'), ('D1', '=C1*2')]:
            book.set(address, value)
        self.assertEqual(book.get('D1'), 20)
        book.apply_batch([{'op': 'set', 'cell': 'A2', 'value': '=D1'}])
        self.assertEqual(book.get('D1'), '#CYCLE!')
        self.assertTrue(book.undo())
        self.assertEqual(book.get('D1'), 20)
        self.assertTrue(book.redo())
        self.assertEqual(book.get('C1'), '#CYCLE!')

    def test_copy_quoted_and_fixed_refs(self):
        book = Workbook()
        for a, v in [('B2', 10), ('C2', 20), ('B3', 30), ('C3', 40)]:
            book.set(a, v)
        book.set('E5', '=IF("B2"="B2",B2+$B2+B$2+$B$2,0)')
        book.copy('E5', 'F6')
        self.assertEqual(book.get('F6'), 100)
        book.set('B2', 1)
        self.assertEqual(book.get('F6'), 91)

    def test_batch_history_branch_and_atomicity(self):
        book = Workbook()
        book.set('A1', 8)
        book.set('B1', '=A1+2')
        book.apply_batch([{'op':'set','cell':'A1','value':4}])
        book.apply_batch([{'op':'copy','source':'B1','destination':'B2'},
                          {'op':'set','cell':'A2','value':7}])
        self.assertEqual(book.get('B2'), 9)
        self.assertTrue(book.undo())
        self.assertEqual(book.get('B2'), 0)
        with self.assertRaises(ValueError):
            book.apply_batch([{'op':'set','cell':'A1','value':99},
                              {'op':'clear','region':'A0'}])
        self.assertEqual(book.get('B1'), 6)
        self.assertTrue(book.redo())
        self.assertEqual(book.get('B2'), 9)
        self.assertTrue(book.undo())
        book.apply_batch([{'op':'set','cell':'C1','value':5}])
        self.assertFalse(book.redo())
        self.assertTrue(book.undo())
        self.assertEqual(book.get('C1'), 0)

    def test_fill_snapshot_and_empty_source(self):
        book = Workbook()
        for a,v in [('A1',3), ('B1','=A1*2'), ('C1',99), ('D1',99)]:
            book.set(a,v)
        book.apply_batch([{'op':'fill','source':'A1:B1','destination':'B1:E1'}])
        self.assertEqual([book.get(a) for a in ('A1','B1','C1','D1','E1')], [3,3,6,3,6])
        book.apply_batch([{'op':'fill','source':'A2','destination':'B1:C1'}])
        self.assertEqual([book.get(a) for a in ('B1','C1')], [0,0])
        self.assertTrue(book.undo())
        self.assertEqual(book.get('C1'), 6)

    def test_invalid_formula_storage_and_atomic_copy(self):
        book = Workbook()
        book.set('B2','=1+')
        self.assertEqual(book.get('B2'), '#PARSE!')
        book.copy('B2','C3')
        self.assertEqual(book.get('C3'), '#PARSE!')
        book.set('B2','=1@2')
        with self.assertRaises(ValueError):
            book.apply_batch([{'op':'set','cell':'A1','value':77},
                              {'op':'copy','source':'B2','destination':'C3'}])
        self.assertEqual(book.get('A1'), 0)
        self.assertEqual(book.get('C3'), '#PARSE!')

    def test_cli_rejects_partial_session_and_retains_original_interface(self):
        with tempfile.TemporaryDirectory() as directory:
            file = Path(directory) / 'work.json'
            file.write_text(json.dumps({'A1':7,'B1':'=A1+5'}))
            run = lambda *args: subprocess.run([sys.executable,'-m','sheet.cli',*args], capture_output=True, text=True)
            old = run(str(file))
            self.assertEqual(old.returncode, 0, old.stderr)
            self.assertEqual(json.loads(old.stdout), {'A1':7,'B1':12})
            file.write_text(json.dumps({'cells':{'A1':5},'commands':[{'op':'batch','edits':[{'op':'set','cell':'A1','value':1}, {'op':'copy','source':'A0','destination':'A1'}]}], 'read':['A1']}))
            bad = run('--session', str(file))
            self.assertNotEqual(bad.returncode, 0)
            self.assertEqual(bad.stdout, '')
            self.assertTrue(bad.stderr.strip())
