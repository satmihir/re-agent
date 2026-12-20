"""Editing-session conformance, including rollback and formula movement."""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from sheet import Workbook


def edit(op, **kwargs):
    return {'op': op, **kwargs}


class SessionTests(unittest.TestCase):
    def test_batch_orders_edits_and_recalculates(self):
        book = Workbook()
        book.set('A1', 1)
        book.set('D1', '=SUM(A1:B1)')
        self.assertEqual(book.get('D1'), 1)
        book.apply_batch([edit('set', cell='A1', value=5),
                          edit('copy', source='A1', destination='B1')])
        self.assertEqual(book.get('D1'), 10)
        self.assertTrue(book.undo())
        self.assertEqual(book.get('D1'), 1)
        self.assertTrue(book.redo())
        self.assertEqual(book.get('D1'), 10)

    def test_failure_rolls_back_state_and_history(self):
        book = Workbook()
        book.set('A1', 1)
        book.apply_batch([edit('set', cell='A1', value=2)])
        with self.assertRaises(ValueError):
            book.apply_batch([edit('set', cell='A1', value=9),
                              edit('set', cell='A0', value=3)])
        self.assertEqual(book.get('A1'), 2)
        self.assertTrue(book.undo())
        self.assertEqual(book.get('A1'), 1)
        self.assertTrue(book.redo())
        self.assertEqual(book.get('A1'), 2)

    def test_history_noops_and_direct_edit(self):
        book = Workbook()
        book.set('A1', 1)
        book.apply_batch([edit('set', cell='A1', value=2)])
        self.assertTrue(book.undo())
        book.apply_batch([])
        book.apply_batch([edit('set', cell='A1', value=1)])
        self.assertTrue(book.redo())
        self.assertTrue(book.undo())
        book.apply_batch([edit('set', cell='A1', value=7)])
        self.assertFalse(book.redo())
        book.set('A1', 8)
        self.assertFalse(book.undo())
        book.apply_batch([edit('set', cell='A1', value=9)])
        book.copy('A1', 'B1')
        self.assertFalse(book.undo())

    def test_fill_tiling_and_mixed_references(self):
        book = Workbook()
        book.set('A1', 2)
        book.set('B1', '=A1+$A$1')
        book.apply_batch([edit('fill', source='B1:A1', destination='C2:F3')])
        self.assertEqual([book.get(a) for a in ('C2', 'D2', 'E2', 'F2')], [2, 4, 2, 4])
        self.assertEqual([book.get(a) for a in ('C3', 'D3', 'E3', 'F3')], [2, 4, 2, 4])
        self.assertTrue(book.undo())
        self.assertEqual(book.get('D2'), 0)
        self.assertTrue(book.redo())
        self.assertEqual(book.get('D2'), 4)
        book.set('A1', 10)
        self.assertEqual(book.get('D2'), 12)

    def test_overlap_uses_snapshot_and_empty_clears(self):
        book = Workbook()
        book.set('A1', 1)
        book.set('B1', 2)
        book.set('D1', 99)
        book.apply_batch([edit('fill', source='A1:B1', destination='B1:E1')])
        self.assertEqual([book.get(a) for a in ('A1','B1','C1','D1','E1')], [1,1,2,1,2])
        book.set('D2', 77)
        book.apply_batch([edit('fill', source='A1:A2', destination='D1:D2')])
        self.assertEqual(book.get('D1'), 1)
        self.assertEqual(book.get('D2'), 0)
        book.apply_batch([edit('clear', region='D2')])
        self.assertTrue(book.undo())
        self.assertEqual(book.get('D2'), 77)
        self.assertTrue(book.redo())
        self.assertEqual(book.get('D2'), 0)
        book.apply_batch([edit('clear', region='E1:B1')])
        self.assertEqual([book.get(a) for a in ('B1','C1','D1','E1')], [0,0,0,0])

    def test_fill_outside_sheet_rolls_back_everything(self):
        book = Workbook()
        book.set('B2', '=A1')
        book.set('A1', 7)
        with self.assertRaises(ValueError):
            book.apply_batch([edit('set', cell='C1', value=3),
                              edit('fill', source='B2', destination='A1')])
        self.assertEqual(book.get('A1'), 7)
        self.assertEqual(book.get('C1'), 0)
        self.assertFalse(book.undo())

    def test_invalid_operations(self):
        book = Workbook()
        bad = [None, {}, {'op':'nope'}, {'op':'set','cell':'A1'},
               {'op':'set','cell':'A1','value':[]},
               {'op':'clear','region':'A1:B1:C1'},
               {'op':'copy','source':'A1','destination':None},
               {'op':'fill','source':'A1','destination':'XFE1'},
               {'op':'clear','region':'A1', 'extra':1}]
        for item in bad:
            with self.subTest(item=item), self.assertRaises(ValueError):
                book.apply_batch([item])

    def test_cli_session_and_backwards_compatibility(self):
        doc = {'cells': {'A1':2, 'B1':'=A1*2'},
               'commands': [
                   {'op':'batch','edits':[edit('set',cell='A1',value=3)]},
                   {'op':'undo'}, {'op':'redo'},
                   {'op':'batch','edits':[edit('fill',source='A1:B1',destination='A2:B2')]},
               ], 'read':['A1','B1','A2','B2']}
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / 'session.json'
            file.write_text(json.dumps(doc))
            proc = subprocess.run([sys.executable,'-m','sheet.cli','--session',str(file)], capture_output=True, text=True)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertEqual(json.loads(proc.stdout), {'values':{'A1':3,'B1':6,'A2':3,'B2':6}, 'outcomes':[True]*4})
            doc['commands'].append({'op':'batch','edits':[{'op':'clear','region':'A0'}]})
            file.write_text(json.dumps(doc))
            proc = subprocess.run([sys.executable,'-m','sheet.cli','--session',str(file)], capture_output=True, text=True)
            self.assertNotEqual(proc.returncode, 0)
            self.assertEqual(proc.stdout, '')
            self.assertTrue(proc.stderr.strip())
