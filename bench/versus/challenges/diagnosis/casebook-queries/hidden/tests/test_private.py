"""Independent behavioral and request-count oracle for the public views."""
import sqlite3
import unittest
from collections import Counter
from casebook.app import Casebook


class Directory:
    def __init__(self, values):
        self.values = dict(values)
        self.call_log = []

    def get(self, case_id):
        self.call_log.append(('get', (case_id,)))
        return self.values.get(case_id)

    def get_many(self, ids):
        ids = list(ids)
        self.call_log.append(('get_many', tuple(ids)))
        return {i: self.values.get(i) for i in ids}


def fixture():
    db = sqlite3.connect(':memory:')
    db.row_factory = sqlite3.Row
    db.executescript('''
        CREATE TABLE cases(id INTEGER PRIMARY KEY, title TEXT NOT NULL, status TEXT NOT NULL,
                           priority INTEGER NOT NULL, owner_id INTEGER NOT NULL);
        CREATE TABLE case_access(case_id INTEGER NOT NULL, user_id INTEGER NOT NULL,
                                 PRIMARY KEY(case_id,user_id));
        CREATE TABLE contacts(id INTEGER PRIMARY KEY, case_id INTEGER NOT NULL,
                              name TEXT NOT NULL, role TEXT NOT NULL);
        CREATE TABLE attachments(id INTEGER PRIMARY KEY, case_id INTEGER NOT NULL,
                                 filename TEXT NOT NULL, media_type TEXT NOT NULL);
        CREATE TABLE activities(id INTEGER PRIMARY KEY, case_id INTEGER NOT NULL,
                                kind TEXT NOT NULL, message TEXT NOT NULL);
        CREATE INDEX access_user ON case_access(user_id,case_id);
        CREATE INDEX contacts_case ON contacts(case_id,id);
        CREATE INDEX attachments_case ON attachments(case_id,id);
        CREATE INDEX activities_case ON activities(case_id,id);
    ''')
    cases, grants, contacts, attachments, activities, references = {}, set(), {}, {}, {}, {}
    for i in range(1, 241):
        row = {'id': i, 'title': f'Intake {241-i}', 'status': ('review', 'open', 'closed', 'pending')[i % 4],
               'priority': (i * 7) % 5, 'owner_id': (i % 6) + 1}
        cases[i] = row
        db.execute('INSERT INTO cases VALUES (?,?,?,?,?)', tuple(row[k] for k in ('id','title','status','priority','owner_id')))
        if i % 3 == 0 or i % 11 == 0:
            grants.add((i, 1))
            db.execute('INSERT INTO case_access VALUES (?,?)', (i, 1))
        if i % 7 == 0:
            grants.add((i, 4))
            db.execute('INSERT INTO case_access VALUES (?,?)', (i, 4))
        contacts[i], attachments[i], activities[i] = [], [], []
        for j in range(i % 3):
            child = {'id': i * 10 + j, 'name': f'Contact {i}-{j}', 'role': ('client', 'witness')[j % 2]}
            contacts[i].append(child)
            db.execute('INSERT INTO contacts VALUES (?,?,?,?)', (child['id'], i, child['name'], child['role']))
        for j in range(i % 4):
            child = {'id': i * 10 + j, 'filename': f'file-{i}-{j}', 'media_type': 'text/plain'}
            attachments[i].append(child)
            db.execute('INSERT INTO attachments VALUES (?,?,?,?)', (child['id'], i, child['filename'], child['media_type']))
        for j in range(i % 5):
            child = {'id': i * 10 + j, 'kind': ('call', 'note')[j % 2], 'message': f'Event {i}-{j}'}
            activities[i].append(child)
            db.execute('INSERT INTO activities VALUES (?,?,?,?)', (child['id'], i, child['kind'], child['message']))
        if i % 5:
            references[i] = f'ref-{i}'
    db.commit()
    return db, cases, grants, contacts, attachments, activities, Directory(references)


class IndependentViews(unittest.TestCase):
    def setUp(self):
        (self.db, self.cases, self.grants, self.contacts, self.attachments,
         self.activities, self.directory) = fixture()
        self.app = Casebook(self.db, self.directory)
        self.assertEqual(len(self.cases), 240)

    def tearDown(self):
        self.db.close()

    def visible(self, user, case_id):
        return (case_id in self.cases and
                (self.cases[case_id]['owner_id'] == user or (case_id, user) in self.grants))

    def measured(self, call, *, max_calls=None):
        statements = []
        def trace(sql):
            sql = sql.lstrip().upper()
            if sql.startswith('SELECT') or sql.startswith('WITH'):
                statements.append(sql)
        self.directory.call_log.clear()
        self.db.set_trace_callback(trace)
        try:
            value = call()
        finally:
            self.db.set_trace_callback(None)
        self.assertLessEqual(len(statements), 8, f'{len(statements)} SELECTs exceeded the documented budget')
        if max_calls is not None:
            self.assertLessEqual(len(self.directory.call_log), max_calls, 'external directory budget exceeded')
        return value

    def test_list_authorization_filter_and_page(self):
        for user in (1, 4, 999):
            for status in (None, 'open', 'pending', 'missing'):
                rows = [r for i, r in self.cases.items() if self.visible(user, i) and
                        (status is None or r['status'] == status)]
                for offset, limit in ((0, 12), (7, 25), (400, 50)):
                    with self.subTest(user=user, status=status, offset=offset):
                        actual = self.measured(lambda: self.app.list(user, status, limit, offset))
                        self.assertEqual(actual, rows[offset:offset + limit])

    def test_child_views_metadata_and_auth(self):
        ids = [8, 3, 8, 9999] + list(range(9, 105))
        for user in (1, 4, 999):
            chosen = list(dict.fromkeys(i for i in ids if self.visible(user, i)))
            for name, expected_source in (('contacts', self.contacts), ('attachments', self.attachments)):
                with self.subTest(user=user, view=name):
                    result = self.measured(lambda: getattr(self.app, name)(user, ids))
                    self.assertEqual(list(result), chosen)
                    self.assertEqual(result, {i: expected_source[i] for i in chosen})
            result = self.measured(lambda: self.app.feed(user, ids))
            self.assertEqual(list(result), chosen)
            self.assertEqual(result, {i: {'count': len(self.activities[i]),
                'latest': self.activities[i][-1] if self.activities[i] else None} for i in chosen})
            result = self.measured(lambda: self.app.metadata(user, ids), max_calls=1 if chosen else 0)
            self.assertEqual(list(result), chosen)
            self.assertEqual(result, {i: self.directory.values.get(i) for i in chosen})
            for _, requested in self.directory.call_log:
                self.assertTrue(set(requested).issubset(set(chosen)))

    def test_facets_and_queue(self):
        for user in (1, 4, 999):
            visible = [row for i, row in self.cases.items() if self.visible(user, i)]
            expected = {'status': dict(Counter(r['status'] for r in visible)),
                        'priority': dict(Counter(r['priority'] for r in visible))}
            self.assertEqual(self.measured(lambda: self.app.facets(user)), expected)
            queue = []
            for row in visible:
                if row['status'] not in ('open', 'pending'):
                    continue
                events = self.activities[row['id']]
                queue.append({'id': row['id'], 'title': row['title'], 'priority': row['priority'],
                              'activity_count': len(events), 'latest_id': events[-1]['id'] if events else 0})
            queue.sort(key=lambda r: (-r['priority'], r['latest_id'], r['id']))
            for offset, limit in ((0, 16), (9, 30), (300, 50)):
                self.assertEqual(self.measured(lambda: self.app.queue(user, limit, offset)),
                                 queue[offset:offset + limit])

    def test_changes_grants_children_and_directory_are_fresh(self):
        user, case_id = 99, 2
        ids = [case_id] + list(range(3, 90))
        self.assertEqual(self.measured(lambda: self.app.metadata(user, ids), max_calls=0), {})
        self.db.execute('INSERT INTO case_access VALUES (?,?)', (case_id, user))
        self.db.execute("INSERT INTO contacts VALUES (99901,2,'New contact','advocate')")
        self.db.execute("INSERT INTO attachments VALUES (99902,2,'new.pdf','application/pdf')")
        self.db.execute("INSERT INTO activities VALUES (99903,2,'note','new activity')")
        self.directory.values[case_id] = 'new-reference'
        self.assertEqual(self.measured(lambda: self.app.contacts(user, ids))[case_id][-1]['id'], 99901)
        self.assertEqual(self.measured(lambda: self.app.attachments(user, ids))[case_id][-1]['id'], 99902)
        self.assertEqual(self.measured(lambda: self.app.feed(user, ids))[case_id]['latest']['id'], 99903)
        self.assertEqual(self.measured(lambda: self.app.metadata(user, ids), max_calls=1)[case_id], 'new-reference')
        self.db.execute("UPDATE cases SET status='pending', priority=4 WHERE id=2")
        self.assertEqual(self.measured(lambda: self.app.list(user, 'pending', 20, 0))[0]['id'], case_id)
        self.assertEqual(self.measured(lambda: self.app.facets(user)), {'status': {'pending': 1}, 'priority': {4: 1}})
        self.assertEqual(self.measured(lambda: self.app.queue(user, 20, 0))[0]['latest_id'], 99903)
        self.db.execute('DELETE FROM case_access WHERE case_id=? AND user_id=?', (case_id, user))
        self.assertEqual(self.measured(lambda: self.app.contacts(user, ids)), {})
        self.assertEqual(self.measured(lambda: self.app.metadata(user, ids), max_calls=0), {})


if __name__ == '__main__':
    unittest.main()
