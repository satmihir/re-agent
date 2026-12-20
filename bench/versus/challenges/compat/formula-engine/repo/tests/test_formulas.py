import unittest
from sheet import Workbook


def calculate(formula, cells=None):
    book = Workbook()
    for key, value in (cells or {}).items():
        book.set(key, value)
    book.set('Z20', formula)
    return book.get('Z20')


class FormulaTests(unittest.TestCase):
    def test_expressions(self):
        cases = [
            ('=1+2*3', 7), ('=(1+2)*3', 9), ('=10-3-2', 5),
            ('=20/5/2', 2), ('=-2*3+8', 2), ('=--4', 4),
            ('=2+3*4=14', True), ('=1<>2', True), ('=3>=3', True),
            ('=2<1', False), ('="abc"<"xyz"', True),
            ('="He said ""hi"""', 'He said "hi"'),
            ('=1/0', '#DIV/0!'), ('="x"+1', '#VALUE!'),
            ('=1<"1"', '#VALUE!'), ('=1<2<3', '#PARSE!'),
            ('=1+', '#PARSE!'), ('=1 @ 2', '#PARSE!'),
            ('=1+(2/0)', '#DIV/0!'), ('=missing(2)', '#NAME?'),
        ]
        for formula, expected in cases:
            with self.subTest(formula=formula):
                self.assertEqual(calculate(formula), expected)

    def test_ranges_and_aggregates(self):
        cells = {'A1': 3, 'B1': 4, 'A2': 5, 'B2': 6}
        self.assertEqual(calculate('=SUM(B2:A1, 2)', cells), 20)
        self.assertEqual(calculate('=mIn(A1:B2)', cells), 3)
        self.assertEqual(calculate('=MAX(A1:B2, 10)', cells), 10)
        self.assertEqual(calculate('=SUM()', cells), '#VALUE!')
        self.assertEqual(calculate('=SUM(A1:B2,"no")', cells), '#VALUE!')
        self.assertEqual(calculate('=A1:B2+1', cells), '#VALUE!')

    def test_if_is_lazy_and_checks_arguments(self):
        self.assertEqual(calculate('=IF(1, 42, 1/0)'), 42)
        self.assertEqual(calculate('=IF(0, 1/0, 7)'), 7)
        self.assertEqual(calculate('=IF(0, 1, 1/0)'), '#DIV/0!')
        self.assertEqual(calculate('=IF(1,2)'), '#VALUE!')
        self.assertEqual(calculate('=IF(1,A1:B2,2)'), '#VALUE!')
        self.assertEqual(calculate('=IF(A1:B2,1,2)'), '#VALUE!')

    def test_error_propagation_order(self):
        self.assertEqual(calculate('=SUM(A1:A2)', {'A1': '=1/0', 'A2': '=nope()'}), '#DIV/0!')
        self.assertEqual(calculate('=nope()+1/0'), '#NAME?')

    def test_empty_and_addresses(self):
        self.assertEqual(calculate('=a1+2'), 2)
        book = Workbook()
        book.set('aa12', 11)
        self.assertEqual(book.get('AA12'), 11)
        with self.assertRaises(ValueError):
            book.set('A0', 1)
