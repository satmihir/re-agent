import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from zipfile import ZipFile

from archivekit import Archive, FileStore, digest, import_bundle, read_jsonl


def item(doc, revision, time, data=None):
    return {'id': doc, 'revision': revision, 'time': time,
            'data': {'nested': [data]}, 'metadata': {'labels': {'flags': ['x']}}}


class Contract(unittest.TestCase):
    def test_view_and_get_are_independent(self):
        archive = Archive([item('one', 1, 1, 'old')])
        archive.get('one')['data']['nested'].append('bad')
        archive.snapshot()[0]['metadata']['labels']['flags'].clear()
        self.assertEqual(archive.get('one'), item('one', 1, 1, 'old'))

    def test_numeric_versions_and_latest(self):
        with tempfile.TemporaryDirectory() as tmp:
            store = FileStore(tmp)
            for n in range(1, 13):
                self.assertEqual(store.save(Archive([item('x', n, n)])), n)
            self.assertEqual(store.versions(), list(range(1, 13)))
            self.assertEqual(store.load().get('x')['revision'], 12)
            self.assertEqual(store.save(Archive()), 13)

    def test_recursive_digest(self):
        self.assertEqual(digest({'b': [{'z': 1, 'a': 2}], 'a': 4}),
                         digest({'a': 4, 'b': [{'a': 2, 'z': 1}]}))
        self.assertNotEqual(digest([1, 2]), digest([2, 1]))

    def test_null_and_invalid_merge_are_atomic(self):
        original = item('one', 1, 10)
        for bad in (None, item('one', 1, 10, 'conflict')):
            archive = Archive([original])
            with self.assertRaises(ValueError):
                archive.merge([item('other', 1, 11), bad])
            self.assertEqual(archive.records(), [original])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'bad.jsonl'; path.write_text('null\n')
            with self.assertRaises(ValueError):
                read_jsonl(path)

    def test_compaction_and_query_boundaries(self):
        archive = Archive([item('x', 1, 10), item('x', 3, 10), item('x', 2, 10), item('y', 1, 20)])
        self.assertEqual([r['revision'] for r in archive.query(10, 20, 'x')], [1, 2, 3])
        self.assertEqual(archive.query(20, 20), [])
        self.assertEqual(archive.compact(1), 2)
        self.assertEqual([(r['id'], r['revision']) for r in archive.records()], [('x', 3), ('y', 1)])

    def test_bundle_path_rejection_and_cli_atomicity(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); store = FileStore(root / 'store')
            store.save(Archive([item('safe', 1, 1)]))
            before = (root / 'store' / 'checkpoint-1.json').read_bytes()
            for name in ('../payload.jsonl', '/records.jsonl', 'C:/records.jsonl',
                         'dir/../note.txt', 'dir\\records.jsonl', './records.jsonl'):
                bundle = root / 'input.zip'
                with ZipFile(bundle, 'w') as z:
                    z.writestr('valid.jsonl', json.dumps(item('new', 1, 2)) + '\n')
                    z.writestr(name, json.dumps(item('x', 1, 3)) + '\n')
                with self.subTest(name=name):
                    with self.assertRaises(ValueError):
                        import_bundle(bundle)
                    result = subprocess.run([sys.executable, '-m', 'archivekit.cli', '--store', str(root / 'store'),
                                             'import-bundle', str(bundle)], capture_output=True)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse(result.stdout.strip())
                    self.assertEqual(store.versions(), [1])
                    self.assertEqual((root / 'store' / 'checkpoint-1.json').read_bytes(), before)
