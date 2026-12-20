import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from cardstream import ContactStore, parse_chunks, write_cards
from cardstream.model import Card


def record(uid, revision, name, deleted=False):
    status = 'STATUS:DELETED\r\n' if deleted else ''
    return (f'BEGIN:VCARD\r\nUID:{uid}\r\nREV:{revision}\r\nFN:{name}\r\n{status}END:VCARD\r\n').encode('utf8')


def parsed(uid, revision, name, deleted=False):
    result = parse_chunks([record(uid, revision, name, deleted)])
    assert not result.errors
    return result.cards[0]


class IndependentTests(unittest.TestCase):
    def test_parser_recovers_across_chunks_and_writer_roundtrips(self):
        raw = (record('first', 1, 'Élodie') + b'BEGIN:VCARD\r\nUID:bad\r\nREV:x\r\nEND:VCARD\r\n'
               + b'BEGIN:VCARD\r\nUID:last\r\nREV:2\r\nitem.EMAIL;TYPE="desk,team":a@b.test\r\n'
               + b'N:West\\;Wing;Name;;;\r\nEND:VCARD\r\n')
        chunks = [raw[i:i+2] for i in range(0, len(raw), 2)]
        result = parse_chunks(iter(chunks))
        self.assertTrue(result.errors)
        self.assertEqual([c.uid for c in result.cards], ['first', 'last'])
        output = write_cards(result.cards)
        again = parse_chunks([output])
        self.assertFalse(again.errors)
        self.assertEqual(write_cards(again.cards), output)
        self.assertEqual(again.cards[0].one('FN'), 'Élodie')
        email = next(p for p in again.cards[1].properties if p.name == 'EMAIL')
        self.assertEqual((email.group, email.params['TYPE']), ('item', ('desk,team',)))
        structured = next(p.value for p in again.cards[1].properties if p.name == 'N')
        self.assertEqual(structured, ('West;Wing', 'Name', '', '', ''))

    def test_different_peer_cursors_and_stale_changes_survive_reload(self):
        origin = ContactStore([parsed('a', 1, 'one'), parsed('b', 2, 'two'), parsed('a', 3, 'gone', True)])
        replica = ContactStore([parsed('b', 5, 'local')])
        page = origin.delta(0, 2)
        self.assertEqual(replica.apply_delta('north', page), 1)
        self.assertEqual(replica.apply_delta('south', page), 0)
        with tempfile.TemporaryDirectory() as temp:
            state = Path(temp) / 'state.json'
            replica.save(state)
            restored = ContactStore.load(state)
            self.assertEqual(restored.apply_delta('north', origin.delta(2, 1)), 1)
            self.assertEqual(restored.apply_delta('south', origin.delta(2, 1)), 0)
            self.assertEqual([card.uid for card in restored.active()], ['b'])
            self.assertEqual(restored.active()[0].one('FN'), 'local')
            self.assertEqual(restored.apply_delta('north', page), 0)
            self.assertEqual([x['seq'] for x in restored.delta(0, 20)['changes']], [1, 2, 3])

    def test_bad_page_has_no_effect_and_valid_page_remains_retryable(self):
        source = ContactStore([parsed('a', 1, 'A'), parsed('b', 1, 'B')])
        dest = ContactStore()
        page = source.delta(0, 2)
        malformed = copy.deepcopy(page)
        malformed['changes'][1]['card'] = {'properties': []}
        with self.assertRaises(ValueError):
            dest.apply_delta('partner', malformed)
        self.assertEqual(dest.delta(0, 10)['changes'], [])
        self.assertEqual(dest.apply_delta('partner', page), 2)
        overlap = source.delta(1, 1)
        self.assertEqual(dest.apply_delta('partner', overlap), 0)
        self.assertEqual([card.uid for card in dest.active()], ['a', 'b'])

    def test_cli_partial_input_followed_by_delta_exchange_and_export(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source, target, raw, delta, output = (root / name for name in ('source.json', 'target.json', 'in.vcf', 'delta.json', 'out.vcf'))
            raw.write_bytes(record('live', 1, 'Living') + b'BEGIN:VCARD\r\nUID:no-rev\r\nEND:VCARD\r\n' + record('dead', 2, 'Deleted', True))
            def run(*args):
                return subprocess.run([sys.executable, '-m', 'cardstream', *map(str, args)], capture_output=True, text=True)
            self.assertEqual(run('import', source, raw).returncode, 1)
            self.assertEqual(run('delta', source, delta, '--after', 0, '--limit', 20).returncode, 0)
            self.assertEqual(len(json.loads(delta.read_text())['changes']), 2)
            self.assertEqual(run('apply', target, 'upstream', delta).returncode, 0)
            self.assertEqual(run('export', target, output).returncode, 0)
            result = parse_chunks([output.read_bytes()])
            self.assertFalse(result.errors)
            self.assertEqual([c.uid for c in result.cards], ['live'])
            self.assertEqual(result.cards[0].one('FN'), 'Living')
