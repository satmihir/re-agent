import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from cardstream import ContactStore, parse_chunks
from cardstream.model import Card, Property


def card(uid, rev, name='', deleted=False):
    raw = (f'BEGIN:VCARD\r\nUID:{uid}\r\nREV:{rev}\r\nFN:{name}\r\n'
           + ('STATUS:DELETED\r\n' if deleted else '') + 'END:VCARD\r\n').encode()
    result = parse_chunks([raw])
    assert not result.errors
    return result.cards[0]


class DeltaTests(unittest.TestCase):
    def test_pages_include_old_revisions_and_tombstones_and_are_snapshots(self):
        a = ContactStore()
        a.merge([card('x', 1, 'one'), card('x', 2, 'two'), card('y', 1, 'why')])
        self.assertEqual(a.merge([card('x', 2, 'tie'), card('y', 0, 'stale')]), 0)
        a.merge([card('x', 3, deleted=True)])
        p1, p2 = a.delta(0, 2), a.delta(2, 2)
        self.assertEqual((p1['from'], p1['through']), (0, 2))
        self.assertEqual((p2['from'], p2['through']), (2, 4))
        self.assertEqual([x['seq'] for x in p1['changes'] + p2['changes']], [1, 2, 3, 4])
        self.assertEqual(Card.from_dict(p1['changes'][0]['card']).one('FN'), 'one')
        self.assertTrue(Card.from_dict(p2['changes'][1]['card']).deleted)
        self.assertEqual(a.delta(4, 2), {'from': 4, 'through': 4, 'changes': []})
        p1['changes'][0]['card']['properties'][0]['value'] = 'tampered'
        self.assertEqual(Card.from_dict(a.delta(0, 1)['changes'][0]['card']).uid, 'x')
        for after, limit in [(-1, 1), (5, 1), (0, 0), (0, -1), (True, 1), (0, True)]:
            with self.subTest(after=after, limit=limit), self.assertRaises(ValueError):
                a.delta(after, limit)

    def test_peers_replay_conflict_and_resume_across_restart(self):
        with tempfile.TemporaryDirectory() as temp:
            a, b = ContactStore(), ContactStore()
            a.merge([card('x', 1, 'A'), card('y', 1, 'Y'), card('x', 2, deleted=True)])
            b.merge([card('y', 5, 'local')])
            first, second = a.delta(0, 2), a.delta(2, 2)
            self.assertEqual(b.apply_delta('site-a', first), 1)
            self.assertEqual(b.apply_delta('site-a', first), 0)
            path = Path(temp) / 'b.json'
            b.save(path)
            b = ContactStore.load(path)
            self.assertEqual(b.apply_delta('site-a', second), 1)
            self.assertEqual([x.uid for x in b.active()], ['y'])
            self.assertEqual(b.active()[0].one('FN'), 'local')
            self.assertEqual(b.apply_delta('other-peer', first), 0)
            relay = b.delta(0, 10)
            c = ContactStore()
            c.apply_delta('site-b', relay)
            self.assertEqual([x.uid for x in c.active()], ['y'])
            self.assertEqual(c.merge([card('x', 1, 'stale')]), 0)
            self.assertEqual(c.merge([card('x', 3, 'returned')]), 1)

    def test_gaps_overlaps_invalid_cards_and_merge_are_atomic(self):
        source, dest = ContactStore(), ContactStore()
        source.merge([card('a', 1), card('b', 1), card('c', 1)])
        first = source.delta(0, 2)
        invalid = copy.deepcopy(first)
        invalid['changes'][1]['card'] = {'properties': []}
        with self.assertRaises(ValueError):
            dest.apply_delta('site', invalid)
        self.assertEqual(dest.delta(0, 10)['changes'], [])
        self.assertEqual(dest.apply_delta('site', first), 2)
        with self.assertRaises(ValueError):
            dest.apply_delta('site', source.delta(1, 2))
        with self.assertRaises(ValueError):
            dest.apply_delta('new', source.delta(2, 1))
        self.assertEqual(dest.delta(2, 5)['changes'], [])
        with self.assertRaises(ValueError):
            dest.merge([card('d', 1), Card([Property('UID', 'broken')])])
        self.assertEqual(dest.delta(2, 5)['changes'], [])
        self.assertEqual(dest.apply_delta('site', source.delta(2, 1)), 1)

    def test_legacy_migration_and_invalid_state(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'legacy.json'
            path.write_text(json.dumps([card('z', 2, deleted=True).as_dict(), card('a', 1).as_dict()]))
            store = ContactStore.load(path)
            self.assertEqual([Card.from_dict(x['card']).uid for x in store.delta(0, 9)['changes']], ['a', 'z'])
            store.save(path)
            data = json.loads(path.read_text())
            self.assertEqual(data['format'], 2)
            self.assertEqual([x.uid for x in ContactStore.load(path).active()], ['a'])
            cases = ['{', '{}', 'null', '[{}]', '{"format":2,"records":[],"journal":[],"peers":{"x":-1}}',
                     '{"format":2,"records":[],"journal":[{"seq":2,"card":{}}],"peers":{}}']
            for bad in cases:
                with self.subTest(bad=bad):
                    path.write_text(bad)
                    with self.assertRaises(ValueError):
                        ContactStore.load(path)
                    result = subprocess.run([sys.executable, '-m', 'cardstream', 'export', str(path), str(path)+'.out'], capture_output=True)
                    self.assertEqual(result.returncode, 2, result.stderr)

    def test_malformed_replays_are_rejected_without_moving_cursor(self):
        source = ContactStore([card('x', 1), card('x', 2)])
        dest = ContactStore()
        page = source.delta(0, 1)
        self.assertEqual(dest.apply_delta('site', page), 1)
        invalid = copy.deepcopy(page)
        invalid['changes'][0]['card'] = {'properties': []}
        with self.assertRaises(ValueError):
            dest.apply_delta('site', invalid)
        bad = copy.deepcopy(source.delta(1, 1))
        bad['changes'][0]['seq'] = 7
        with self.assertRaises(ValueError):
            dest.apply_delta('site', bad)
        self.assertEqual(dest.apply_delta('site', source.delta(1, 1)), 1)
        self.assertEqual(dest.active()[0].rev, 2)

    def test_cli_paged_exchange_and_invalid_page(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            a, b, src, page = [root / p for p in ('a.json', 'b.json', 'in.vcf', 'page.json')]
            src.write_bytes(b'BEGIN:VCARD\r\nUID:x\r\nREV:1\r\nFN:One\r\nEND:VCARD\r\n')
            def cli(*args):
                return subprocess.run([sys.executable, '-m', 'cardstream', *map(str, args)], capture_output=True, text=True)
            self.assertEqual(cli('import', a, src).returncode, 0)
            self.assertEqual(cli('delta', a, page, '--after', '0', '--limit', '1').returncode, 0)
            self.assertEqual(json.loads(page.read_text())['through'], 1)
            self.assertEqual(cli('apply', b, 'site-a', page).stdout.strip(), '1 changed')
            self.assertEqual(cli('apply', b, 'site-a', page).stdout.strip(), '0 changed')
            before = b.read_bytes()
            page.write_text('{broken')
            self.assertEqual(cli('apply', b, 'site-a', page).returncode, 2)
            self.assertEqual(b.read_bytes(), before)
            self.assertEqual(cli('delta', a, page, '--after', '100', '--limit', '1').returncode, 2)
