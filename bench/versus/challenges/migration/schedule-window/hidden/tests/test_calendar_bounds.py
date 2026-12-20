import unittest

from scheduler.availability import available
from scheduler.expand import expand


class CalendarBounds(unittest.TestCase):
    def test_same_day_at_both_extrema(self):
        for day in ('0001-01-01', '9999-12-31'):
            with self.subTest(day=day):
                schedule = {'weekly': {}, 'overrides': {day: [{'start': '09:00', 'end': '17:00'}]}}
                self.assertEqual(expand(schedule, day + 'T08:00', day + 'T12:00'),
                                 [(day + 'T09:00', day + 'T12:00')])
                self.assertTrue(available(schedule, day + 'T09:00', day + 'T12:00'))

    def test_last_date_overnight_and_exclusions(self):
        schedule = {
            'weekly': {},
            'overrides': {
                '9999-12-30': [{'start': '23:00', 'end': '03:00'}],
                '9999-12-31': [{'start': '23:00', 'end': '02:00'}],
            },
            'exclusions': [{'start': '9999-12-31T23:40', 'end': '9999-12-31T23:50'}],
        }
        self.assertEqual(expand(schedule, '9999-12-31T00:00', '9999-12-31T02:00'),
                         [('9999-12-31T00:00', '9999-12-31T02:00')])
        self.assertEqual(expand(schedule, '9999-12-31T23:30', '9999-12-31T23:59'),
                         [('9999-12-31T23:30', '9999-12-31T23:40'),
                          ('9999-12-31T23:50', '9999-12-31T23:59')])

    def test_first_date_overnight_and_invalid_ranges(self):
        schedule = {'weekly': {}, 'overrides': {'0001-01-01': [{'start': '23:00', 'end': '02:00'}]}}
        self.assertEqual(expand(schedule, '0001-01-01T23:30', '0001-01-02T01:00'),
                         [('0001-01-01T23:30', '0001-01-02T01:00')])
        with self.assertRaises(ValueError):
            expand(schedule, '0001-01-01T09:00', '0001-01-01T09:00')
        with self.assertRaises(ValueError):
            expand(schedule, '9999-12-31T23:59', '9999-12-31T23:60')
