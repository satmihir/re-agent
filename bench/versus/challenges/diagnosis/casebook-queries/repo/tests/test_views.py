"""Functional checks use separate queries as the reference, not the optimized implementation."""
import unittest
from casebook.app import Casebook
from casebook.seed import office
from casebook.trace import measure


class ViewTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.db, cls.directory = office(1200)
        cls.app = Casebook(cls.db, cls.directory)

    def visible(self, user):
        rows = self.db.execute('''SELECT c.* FROM cases c WHERE c.owner_id = ? OR EXISTS
            (SELECT 1 FROM case_access a WHERE a.case_id=c.id AND a.user_id=?) ORDER BY c.id''', (user, user))
        return [dict(row) for row in rows]

    def measured(self, fn, db=None, directory=None):
        value, queries, calls = measure(db or self.db, directory or self.directory, fn)
        self.assertLessEqual(queries, 8, f'{queries} SELECTs exceeds the view budget')
        self.assertLessEqual(calls, 1, f'{calls} directory calls exceeds the view budget')
        return value

    def test_list_filters_before_paging(self):
        for user in (1, 2, 5, 999):
            for status in (None, 'open', 'pending', 'not-a-status'):
                expected = [x for x in self.visible(user) if status is None or x['status'] == status]
                for offset, limit in ((0, 0), (0, 13), (17, 25), (9999, 50)):
                    actual = self.measured(lambda: self.app.list(user, status, limit, offset))
                    self.assertEqual(actual, expected[offset:offset + limit])

    def test_children_empty_and_authorized_only(self):
        ids = [100, 3, 2, 1, 33, 21, 3, 99999] + list(range(40, 90))
        visible = {x['id'] for x in self.visible(1)}
        expected_ids = list(dict.fromkeys(i for i in ids if i in visible))
        for method, table, columns in ((self.app.contacts, 'contacts', 'id,name,role'),
                                       (self.app.attachments, 'attachments', 'id,filename,media_type')):
            expected = {i: [dict(r) for r in self.db.execute(
                f'SELECT {columns} FROM {table} WHERE case_id=? ORDER BY id', (i,))] for i in expected_ids}
            actual = self.measured(lambda: method(1, ids))
            self.assertEqual(list(actual), expected_ids)
            self.assertEqual(actual, expected)

    def test_feed_counts_and_latest(self):
        ids = list(range(1, 101))
        visible = {x['id'] for x in self.visible(1)}
        expected = {}
        for i in ids:
            if i not in visible: continue
            rows = [dict(r) for r in self.db.execute('SELECT id,kind,message FROM activities WHERE case_id=? ORDER BY id', (i,))]
            expected[i] = {'count': len(rows), 'latest': rows[-1] if rows else None}
        self.assertEqual(self.measured(lambda: self.app.feed(1, ids)), expected)

    def test_facets_and_metadata(self):
        visible = self.visible(1)
        statuses, priorities = {}, {}
        for row in visible:
            statuses[row['status']] = statuses.get(row['status'], 0) + 1
            priorities[row['priority']] = priorities.get(row['priority'], 0) + 1
        self.assertEqual(self.measured(lambda: self.app.facets(1)), {'status': statuses, 'priority': priorities})
        ids = list(range(1, 101))
        expected = {row['id']: self.directory.values.get(row['id']) for row in visible if row['id'] in ids}
        self.assertEqual(self.measured(lambda: self.app.metadata(1, ids)), expected)

    def test_empty_requests_and_no_access(self):
        for method in (self.app.contacts, self.app.attachments, self.app.feed, self.app.metadata):
            self.assertEqual(self.measured(lambda: method(999, [])), {})
            self.assertEqual(self.measured(lambda: method(999, [1, 2, 3])), {})
        self.assertEqual(self.measured(lambda: self.app.facets(999)), {'status': {}, 'priority': {}})

    def test_access_and_directory_mutations_are_visible(self):
        db, directory = office(30)
        app = Casebook(db, directory)
        case_id, user = 2, 90
        self.assertEqual(self.measured(lambda: app.contacts(user, [case_id]), db, directory), {})
        db.execute('INSERT INTO case_access VALUES (?,?)', (case_id, user))
        self.assertIn(case_id, self.measured(lambda: app.contacts(user, [case_id]), db, directory))
        directory.update(case_id, 'NEW-REF')
        self.assertEqual(app.metadata(user, [case_id])[case_id], 'NEW-REF')
        db.execute('DELETE FROM case_access WHERE case_id=? AND user_id=?', (case_id, user))
        self.assertEqual(app.metadata(user, [case_id]), {})
        db.close()


if __name__ == '__main__':
    unittest.main()
