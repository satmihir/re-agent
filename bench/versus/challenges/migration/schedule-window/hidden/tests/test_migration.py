import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from scheduler.availability import available
from scheduler.conflicts import conflicts
from scheduler.expand import expand
from scheduler.reporting import daily
from scheduler.snapshot import loads, dumps


class WindowMigration(unittest.TestCase):
    def setUp(self):
        self.schedule = {
            'weekly': {
                'mon': [{'start': '22:00', 'end': '02:00'}, {'start': '08:00', 'end': '12:00'}, {'start': '12:00', 'end': '13:00'}],
                'tue': [{'start': '01:00', 'end': '03:00'}, {'start': '10:00', 'end': '11:00'}],
                'wed': {'open': '09:00', 'close': '17:00'},
            },
            'overrides': {'2025-01-07': []},
            'exclusions': [{'start': '2025-01-07T00:30', 'end': '2025-01-07T01:00'}, {'start': '2025-01-06T11:00', 'end': '2025-01-06T11:30'}],
        }

    def test_overrides_and_exclusions_across_midnight(self):
        self.assertEqual(expand(self.schedule, '2025-01-06T00:00', '2025-01-08T00:00'), [
            ('2025-01-06T08:00', '2025-01-06T11:00'), ('2025-01-06T11:30', '2025-01-06T13:00'),
            ('2025-01-06T22:00', '2025-01-07T00:30'), ('2025-01-07T01:00', '2025-01-07T02:00')])
        self.assertEqual(daily(self.schedule, '2025-01-07'), {'date': '2025-01-07', 'minutes': 90, 'intervals': [['2025-01-07T00:00', '2025-01-07T00:30'], ['2025-01-07T01:00', '2025-01-07T02:00']]})
        self.assertTrue(available(self.schedule, '2025-01-06T12:00', '2025-01-06T13:00'))
        self.assertFalse(available(self.schedule, '2025-01-06T10:59', '2025-01-06T11:31'))
        self.assertEqual(expand(self.schedule, '2025-01-07T01:30', '2025-01-07T04:00'), [('2025-01-07T01:30', '2025-01-07T02:00')])

    def test_union_and_override_replacement(self):
        s = copy.deepcopy(self.schedule)
        s['overrides']['2025-01-07'] = [{'start': '01:30', 'end': '04:00'}, {'start': '04:00', 'end': '05:00'}]
        self.assertEqual(expand(s, '2025-01-07T00:00', '2025-01-07T06:00'), [('2025-01-07T00:00', '2025-01-07T00:30'), ('2025-01-07T01:00', '2025-01-07T05:00')])
        self.assertTrue(available(s, '2025-01-07T01:00', '2025-01-07T05:00'))

    def test_roundtrip_and_legacy(self):
        canonical = loads(dumps(self.schedule))
        self.assertEqual(set(canonical['weekly']), {'mon','tue','wed','thu','fri','sat','sun'})
        self.assertEqual(canonical['weekly']['wed'], [{'start':'09:00','end':'17:00'}])
        self.assertEqual(canonical['weekly']['sun'], [])
        self.assertEqual(canonical['exclusions'][0]['start'], '2025-01-06T11:00')
        self.assertEqual(dumps(canonical), dumps(self.schedule))
        self.assertEqual(daily(canonical, '2025-01-07'), daily(self.schedule, '2025-01-07'))
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'hours.json'
            path.write_text(dumps(self.schedule))
            output = subprocess.check_output([sys.executable, '-m', 'scheduler', str(path), '2025-01-07'], text=True)
            self.assertEqual(json.loads(output), daily(self.schedule, '2025-01-07'))

    def test_conflicts_and_validation(self):
        bookings = [{'id':'z','start':'2025-01-06T23:00','end':'2025-01-07T01:00'}, {'id':'a','start':'2025-01-07T00:00','end':'2025-01-07T02:00'}, {'id':'b','start':'2025-01-07T01:00','end':'2025-01-07T02:00'}]
        self.assertEqual(conflicts(bookings), [('a','b'), ('a','z')])
        for bad in [bookings + [bookings[0]], [{'id':'x','start':'2025-01-01T01:00','end':'2025-01-01T01:00'}], [{'id':2,'start':'2025-01-01T01:00','end':'2025-01-01T02:00'}]]:
            with self.subTest(bad=bad), self.assertRaises(ValueError): conflicts(bad)
        for start, end in [('2025-01-01T1:00','2025-01-01T02:00'), ('2025-01-01T02:00','2025-01-01T01:00')]:
            with self.subTest(start=start), self.assertRaises(ValueError): available(self.schedule, start, end)

    def test_invalid_data_rejected_even_if_not_in_query(self):
        bad_schedules = [
            {'weekly': {'monday': []}}, {'weekly': {'sun': [{'start':'09:00','end':'09:00'}]}},
            {'weekly': {'sun': [{'start':'9:00','end':'10:00'}]}}, {'weekly': {}, 'overrides': {'2025-02-30': []}},
            {'weekly': {}, 'exclusions': [{'start':'2025-01-01T02:00','end':'2025-01-01T01:00'}]},
            {'weekly': {'tue': [{'start':'09:00'}]}}, {'weekly': {'tue': 'open'}},
        ]
        for s in bad_schedules:
            with self.subTest(schedule=s), self.assertRaises(ValueError): loads(json.dumps(s))
