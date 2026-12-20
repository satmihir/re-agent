"""Exercise ordinary case edits and ensure the read views see current state."""
import sqlite3
import unittest
from casebook.app import Casebook
from casebook.directory import MetadataDirectory
from casebook.schema import connect, create
from casebook import workflow


class WorkflowTests(unittest.TestCase):
    def setUp(self):
        self.db = connect()
        create(self.db)
        self.directory = MetadataDirectory()
        self.app = Casebook(self.db, self.directory)
        workflow.create_case(self.db, 7, 'Help with housing', 'open', 2, 1)

    def tearDown(self):
        self.db.close()

    def test_open_case_appears_only_to_owner(self):
        self.assertEqual([r['id'] for r in self.app.list(1)], [7])
        self.assertEqual(self.app.list(2), [])
        self.assertEqual(self.app.contacts(1, [7]), {7: []})
        self.assertEqual(self.app.attachments(1, [7]), {7: []})
        self.assertEqual(self.app.feed(1, [7]), {7: {'count': 0, 'latest': None}})

    def test_grant_and_revocation_are_immediate_and_idempotent(self):
        workflow.grant(self.db, 1, 7, 2)
        workflow.grant(self.db, 1, 7, 2)
        self.assertEqual([r['id'] for r in self.app.list(2)], [7])
        with self.assertRaises(PermissionError):
            workflow.grant(self.db, 2, 7, 3)
        with self.assertRaises(PermissionError):
            workflow.revoke(self.db, 2, 7, 2)
        workflow.revoke(self.db, 1, 7, 2)
        workflow.revoke(self.db, 1, 7, 2)
        self.assertEqual(self.app.list(2), [])
        self.assertEqual([r['id'] for r in self.app.list(1)], [7])

    def test_edits_and_children_appear_in_read_views(self):
        workflow.grant(self.db, 1, 7, 2)
        workflow.update_case(self.db, 2, 7, title='Updated title', status='pending', priority=4)
        workflow.add_contact(self.db, 2, 7, 11, 'A. Client', 'client')
        workflow.attach(self.db, 2, 7, 13, 'report.txt', 'text/plain')
        workflow.record_activity(self.db, 2, 7, 17, 'note', 'Spoke to client')
        self.assertEqual(self.app.list(1, 'open'), [])
        self.assertEqual(self.app.list(1, 'pending')[0]['title'], 'Updated title')
        self.assertEqual(self.app.facets(1), {'status': {'pending': 1}, 'priority': {4: 1}})
        self.assertEqual(self.app.contacts(1, [7])[7], [{'id': 11, 'name': 'A. Client', 'role': 'client'}])
        self.assertEqual(self.app.attachments(1, [7])[7], [{'id': 13, 'filename': 'report.txt', 'media_type': 'text/plain'}])
        self.assertEqual(self.app.feed(1, [7])[7], {'count': 1, 'latest': {'id': 17, 'kind': 'note', 'message': 'Spoke to client'}})

    def test_unauthorized_write_is_rejected(self):
        operations = [
            lambda: workflow.update_case(self.db, 2, 7, title='Not allowed'),
            lambda: workflow.add_contact(self.db, 2, 7, 11, 'Name', 'client'),
            lambda: workflow.attach(self.db, 2, 7, 13, 'doc', 'text/plain'),
            lambda: workflow.record_activity(self.db, 2, 7, 17, 'note', 'message'),
        ]
        for operation in operations:
            with self.subTest(operation=operation), self.assertRaises(PermissionError):
                operation()
        self.assertEqual(self.app.list(1)[0]['title'], 'Help with housing')
        self.assertEqual(self.app.contacts(1, [7]), {7: []})
        self.assertEqual(self.app.attachments(1, [7]), {7: []})
        self.assertEqual(self.app.feed(1, [7])[7]['count'], 0)

    def test_validation_does_not_partially_update(self):
        with self.assertRaises(ValueError):
            workflow.update_case(self.db, 1, 7, title='valid title', status='unknown')
        self.assertEqual(self.app.list(1)[0]['title'], 'Help with housing')
        with self.assertRaises(ValueError):
            workflow.create_case(self.db, 8, 'New', 'open', 9, 1)
        with self.assertRaises(ValueError):
            workflow.add_contact(self.db, 1, 7, 12, '', 'client')
        with self.assertRaises(sqlite3.IntegrityError):
            workflow.create_case(self.db, 7, 'Duplicate', 'open', 1, 1)

    def test_caller_controls_rollback(self):
        self.db.commit()
        workflow.update_case(self.db, 1, 7, status='closed')
        workflow.record_activity(self.db, 1, 7, 17, 'note', 'temp')
        self.db.rollback()
        self.assertEqual(self.app.list(1)[0]['status'], 'open')
        self.assertEqual(self.app.feed(1, [7])[7]['count'], 0)


if __name__ == '__main__':
    unittest.main()
