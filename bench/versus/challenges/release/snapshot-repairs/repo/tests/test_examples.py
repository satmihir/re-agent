"""Selected public reports reproduced with small input examples."""
import unittest
from archivekit import Archive, digest


def entry(revision, time=10):
    return {'id': 'desk', 'revision': revision, 'time': time,
            'data': {'balance': 8}, 'metadata': {'tags': ['daily']}}


class Examples(unittest.TestCase):
    def test_snapshot_does_not_leak_nested_changes(self):
        archive = Archive([entry(1)])
        archive.snapshot()[0]['metadata']['tags'].append('edited')
        self.assertEqual(archive.snapshot()[0]['metadata']['tags'], ['daily'])

    def test_digest_stable_for_object_order(self):
        self.assertEqual(digest({'b': 2, 'a': 1}), digest({'a': 1, 'b': 2}))

    def test_end_is_excluded(self):
        archive = Archive([entry(1, 10), entry(2, 20)])
        self.assertEqual([e['revision'] for e in archive.query(10, 20)], [1])
