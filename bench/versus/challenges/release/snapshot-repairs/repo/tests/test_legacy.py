import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from archivekit import Archive, FileStore, export_bundle, import_bundle, read_jsonl, write_jsonl


def entry(doc='a', rev=1, time=10, value=1):
    return {'id': doc, 'revision': rev, 'time': time,
            'data': {'value': value}, 'metadata': {'source': 'desk'}}


class Legacy(unittest.TestCase):
    def test_append_snapshot_and_duplicate(self):
        archive = Archive([entry(), entry('b', 1, 5), entry('a', 2, 12, 3)])
        self.assertFalse(archive.append(entry()))
        self.assertEqual([x['id'] for x in archive.snapshot()], ['a', 'b'])
        self.assertEqual(archive.get('a')['data'], {'value': 3})
        self.assertEqual([x['time'] for x in archive.query(0, 11)], [5, 10])
        with self.assertRaises(ValueError):
            archive.append(entry('a', 1, 10, 999))

    def test_roundtrip_store_jsonl_and_zip(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            items = [entry('x', 1), entry('x', 2, 11)]
            archive = Archive(items)
            store = FileStore(root / 'store')
            self.assertEqual(store.save(archive), 1)
            self.assertEqual(store.save(archive), 2)
            self.assertEqual(store.versions(), [1, 2])
            self.assertEqual(store.load().records(), items)
            write_jsonl(root / 'entries.jsonl', items)
            self.assertEqual(read_jsonl(root / 'entries.jsonl'), items)
            export_bundle(root / 'entries.zip', items)
            self.assertEqual(import_bundle(root / 'entries.zip'), items)
            self.assertEqual(archive.compact(1), 1)
            self.assertEqual(archive.records(), [items[1]])

    def test_cli_import_and_query(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / 'source.jsonl'
            write_jsonl(source, [entry()])
            command = [sys.executable, '-m', 'archivekit.cli', '--store', str(root / 'store')]
            result = subprocess.run(command + ['import-jsonl', str(source)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout), {'added': 1, 'version': 1})
            result = subprocess.run(command + ['snapshot'], capture_output=True, text=True)
            self.assertEqual(json.loads(result.stdout), [entry()])

    def test_invalid_record_rejected(self):
        archive = Archive()
        with self.assertRaises(ValueError):
            archive.append(entry(rev=0))
        self.assertEqual(archive.records(), [])

    def test_record_input_is_copied_and_history_is_detached(self):
        source = entry()
        archive = Archive([source])
        source['data']['value'] = 99
        history = archive.records()
        history[0]['metadata']['source'] = 'changed'
        self.assertEqual(archive.records(), [entry()])

    def test_records_validate_names_and_types(self):
        archive = Archive()
        for bad in (entry('bad/name'), entry('', 1), entry(rev=True), entry(time=-1)):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    archive.append(bad)
        self.assertEqual(archive.records(), [])

    def test_duplicate_merge_and_conflict(self):
        archive = Archive([entry()])
        self.assertEqual(archive.merge([entry(), entry('b')]), 1)
        self.assertEqual(len(archive.records()), 2)
        with self.assertRaises(ValueError):
            archive.merge([entry(value=7)])
        self.assertEqual(archive.get('a')['data']['value'], 1)

    def test_query_filter_and_order(self):
        archive = Archive([entry('z', 1, 4), entry('a', 1, 4), entry('z', 2, 3)])
        self.assertEqual([(x['id'], x['revision']) for x in archive.query(0, 5)],
                         [('z', 2), ('a', 1), ('z', 1)])
        self.assertEqual(len(archive.query(0, 5, 'a')), 1)
        with self.assertRaises(ValueError):
            archive.query(5, 4)

    def test_compact_keeps_input_order(self):
        archive = Archive([entry('a', 1, 1), entry('b', 1, 2), entry('a', 2, 3)])
        self.assertEqual(archive.compact(1), 1)
        self.assertEqual([(x['id'], x['revision']) for x in archive.records()], [('b', 1), ('a', 2)])
        with self.assertRaises(ValueError):
            archive.compact(0)

    def test_missing_checkpoints_and_bad_schema(self):
        with tempfile.TemporaryDirectory() as tmp:
            store = FileStore(tmp)
            with self.assertRaises(FileNotFoundError):
                store.load()
            (Path(tmp) / 'checkpoint-1.json').write_text('{"version":99,"records":[]}')
            with self.assertRaises(ValueError):
                store.load(1)

    def test_malformed_jsonl_does_not_import(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'bad.jsonl'
            path.write_text(json.dumps(entry()) + '\nnot-json\n')
            with self.assertRaises(ValueError):
                read_jsonl(path)

    def test_cli_missing_order_record_keeps_store(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / 'invalid.jsonl'; source.write_text('not-json\n')
            command = [sys.executable, '-m', 'archivekit.cli', '--store', str(root / 'store')]
            result = subprocess.run(command + ['import-jsonl', str(source)], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(result.stdout.strip())
            self.assertEqual(FileStore(root / 'store').versions(), [])
