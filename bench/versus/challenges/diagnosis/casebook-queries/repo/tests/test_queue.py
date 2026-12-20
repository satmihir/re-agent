"""Work queue sorting, authorization and updates."""
import unittest
from casebook.app import Casebook
from casebook.seed import office
from casebook.trace import measure


class QueueTests(unittest.TestCase):
    def setUp(self):
        self.db, self.directory = office(800)
        self.app = Casebook(self.db, self.directory)

    def tearDown(self):
        self.db.close()

    def expected_queue(self, user):
        candidates = self.db.execute('''SELECT c.id,c.title,c.priority FROM cases c
            WHERE c.status IN ('open','pending') AND (c.owner_id=? OR EXISTS
            (SELECT 1 FROM case_access a WHERE a.case_id=c.id AND a.user_id=?))''', (user, user))
        expected = []
        for row in candidates:
            activities = self.db.execute('SELECT id FROM activities WHERE case_id=? ORDER BY id', (row['id'],)).fetchall()
            expected.append({'id': row['id'], 'title': row['title'], 'priority': row['priority'],
                             'activity_count': len(activities), 'latest_id': activities[-1][0] if activities else 0})
        return sorted(expected, key=lambda x: (-x['priority'], x['latest_id'], x['id']))

    def test_sorted_after_authorization_and_before_pagination(self):
        for user in (1, 2, 4, 999):
            expected = self.expected_queue(user)
            for offset, limit in ((0, 0), (0, 20), (11, 37), (9999, 50)):
                actual, count, _ = measure(self.db, self.directory, lambda: self.app.queue(user, limit, offset))
                self.assertEqual(actual, expected[offset:offset + limit])
                self.assertLessEqual(count, 8)

    def test_queue_reflects_edits(self):
        before = self.expected_queue(1)
        self.db.execute("UPDATE cases SET status='closed' WHERE id=?", (before[0]['id'],))
        actual, count, _ = measure(self.db, self.directory, lambda: self.app.queue(1, 20, 0))
        self.assertEqual(actual, self.expected_queue(1)[:20])
        self.assertLessEqual(count, 8)

    def test_invalid_page(self):
        with self.assertRaises(ValueError): self.app.queue(1, 51)
        with self.assertRaises(ValueError): self.app.queue(1, 1, -1)
