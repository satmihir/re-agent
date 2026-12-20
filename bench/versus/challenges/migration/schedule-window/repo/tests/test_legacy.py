import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from scheduler.expand import expand
from scheduler.availability import available
from scheduler.conflicts import conflicts
from scheduler.snapshot import dumps, loads
from scheduler.reporting import daily

SCHEDULE = {'weekly': {'mon': {'open': '09:00', 'close': '17:00'}, 'tue': {'open': '10:00', 'close': '12:30'}}}


class LegacyTests(unittest.TestCase):
    def test_expansion_and_availability(self):
        self.assertEqual(expand(SCHEDULE, '2025-01-06T08:00', '2025-01-07T11:00'), [('2025-01-06T09:00', '2025-01-06T17:00'), ('2025-01-07T10:00', '2025-01-07T11:00')])
        self.assertTrue(available(SCHEDULE, '2025-01-06T09:00', '2025-01-06T17:00'))
        self.assertFalse(available(SCHEDULE, '2025-01-06T08:59', '2025-01-06T09:01'))

    def test_conflicts_are_half_open(self):
        bookings = [{'id': 'b', 'start': '2025-01-06T10:00', 'end': '2025-01-06T11:00'}, {'id': 'a', 'start': '2025-01-06T10:30', 'end': '2025-01-06T11:30'}, {'id': 'c', 'start': '2025-01-06T11:30', 'end': '2025-01-06T12:00'}]
        self.assertEqual(conflicts(bookings), [('a', 'b')])

    def test_report_snapshot_and_cli(self):
        report = daily(loads(dumps(SCHEDULE)), '2025-01-06')
        self.assertEqual(report, {'date': '2025-01-06', 'minutes': 480, 'intervals': [['2025-01-06T09:00', '2025-01-06T17:00']]})
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'schedule.json'
            path.write_text(json.dumps(SCHEDULE))
            result = subprocess.check_output([sys.executable, '-m', 'scheduler', str(path), '2025-01-06'], text=True)
            self.assertEqual(json.loads(result), report)

    def test_empty_range(self):
        with self.assertRaises(ValueError):
            expand(SCHEDULE, '2025-01-06T09:00', '2025-01-06T09:00')
