"""Compatibility cases from the original calculator."""
import unittest
from sheet import Workbook


class V1Tests(unittest.TestCase):
    def test_arithmetic_and_literal_cells(self):
        book = Workbook()
        book.set('A1', 4)
        book.set('A2', 6)
        book.set('B1', '=A1+A2*2')
        self.assertEqual(book.get('B1'), 16)
        book.set('B2', 'ready')
        self.assertEqual(book.get('B2'), 'ready')

    def test_sum_and_zero_for_empty_cells(self):
        book = Workbook()
        book.set('A1', 3)
        book.set('A2', 8)
        book.set('B1', '=SUM(A1,A2,C1)')
        self.assertEqual(book.get('B1'), 11)
