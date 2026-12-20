import unittest
from cardstream.syntax import parse_property


class SyntaxTests(unittest.TestCase):
    def test_parameter_case_and_empty_quoted_value(self):
        p = parse_property('phone.TEL;type=home,"work,desk";label="":555')
        self.assertEqual((p.group, p.name, p.value), ('phone', 'TEL', '555'))
        self.assertEqual(p.params, {'TYPE': ('home', 'work,desk'), 'LABEL': ('',)})

    def test_invalid_content(self):
        for line in ['FN;TYPE=home;type=work:x', 'FN;TYPE:x', 'FN;=x:y', '.FN:x',
                     'FN;ENCODING=OTHER:x', 'FN;ENCODING=BASE64:/w==', 'FN:oops\\',
                     'FN;LABEL="ab""cd":x', 'FN;LABEL="ab"x:y']:
            with self.subTest(line=line), self.assertRaises(ValueError):
                parse_property(line)
