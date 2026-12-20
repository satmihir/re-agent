import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from cardstream import ContactStore, parse_chunks, write_cards


def record(uid, rev, name='', status='ACTIVE'):
    return (f'BEGIN:VCARD\r\nUID:{uid}\r\nREV:{rev}\r\nSTATUS:{status}\r\n'
            f'FN:{name}\r\nEND:VCARD\r\n').encode()


def parsed(*raw):
    result = parse_chunks(raw)
    assert not result.errors
    return result.cards


class SyncTests(unittest.TestCase):
    def test_merge_versions_ties_tombstones_and_reload(self):
        with tempfile.TemporaryDirectory() as directory:
            store = ContactStore()
            first = parsed(record('b', 3, 'B'), record('a', 1, 'A'))
            self.assertEqual(store.merge(first), 2)
            self.assertEqual([c.uid for c in store.active()], ['a', 'b'])
            self.assertEqual(store.merge(first), 0)
            self.assertEqual(store.merge(parsed(record('a', 1, 'tie'), record('a', 0, 'stale'))), 0)
            self.assertEqual(store.active()[0].one('FN'), 'A')
            self.assertEqual(store.merge(parsed(record('a', 2, status='DELETED'))), 1)
            self.assertEqual([c.uid for c in store.active()], ['b'])
            path = Path(directory) / 'store.json'
            store.save(path)
            loaded = ContactStore.load(path)
            self.assertEqual(loaded.merge(parsed(record('a', 1, 'stale'), record('a', 2, 'tie'))), 0)
            self.assertEqual([c.uid for c in loaded.active()], ['b'])
            self.assertEqual(loaded.merge(parsed(record('a', 3, 'returned'))), 1)
            self.assertEqual([c.uid for c in loaded.active()], ['a', 'b'])
            self.assertEqual(loaded.active()[0].one('FN'), 'returned')

    def test_cli_partial_import_export_and_idempotent_reimport(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            state, source, output = root / 'state.json', root / 'batch.vcf', root / 'out.vcf'
            source.write_bytes(record('x', 4, 'Old') + b'BEGIN:VCARD\r\nUID:no-rev\r\nEND:VCARD\r\n'
                               + record('y', 1, 'Other') + record('x', 5, status='DELETED'))
            def cli(*args):
                return subprocess.run([sys.executable, '-m', 'cardstream', *map(str, args)], capture_output=True, text=True)
            first = cli('import', state, source)
            self.assertEqual(first.returncode, 1)
            self.assertIn('3 cards, 3 changed', first.stdout)
            self.assertTrue(first.stderr)
            second = cli('import', state, source)
            self.assertEqual(second.returncode, 1)
            self.assertIn('3 cards, 0 changed', second.stdout)
            exported = cli('export', state, output)
            self.assertEqual(exported.returncode, 0, exported.stderr)
            result = parse_chunks([output.read_bytes()])
            self.assertFalse(result.errors)
            self.assertEqual([c.uid for c in result.cards], ['y'])
            self.assertEqual(output.read_bytes(), write_cards(result.cards))
            missing = cli('import', state, root / 'absent.vcf')
            self.assertEqual(missing.returncode, 2)
