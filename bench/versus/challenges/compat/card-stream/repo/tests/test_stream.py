import base64
import random
import unittest

from cardstream import parse_chunks, write_cards
from cardstream.model import Card, Property


def framed(*lines):
    return ('\r\n'.join(lines) + '\r\n').encode('utf-8')


def chunks(data, n):
    return [data[i:i+n] for i in range(0, len(data), n)]


def names(card, name):
    return [p for p in card.properties if p.name == name]


class StreamTests(unittest.TestCase):
    def test_chunk_boundaries_unfold_and_preserve_utf8(self):
        data = framed('BEGIN:VCARD', 'UID:one', 'REV:7', 'FN:Zoë 🌿',
                      'NOTE:multi', '  space', '\tand tab', 'END:VCARD',
                      'BEGIN:VCARD', 'UID:two', 'REV:0', 'FN:二', 'END:VCARD')
        for size in [1, 2, 3, 7, 16, 1024]:
            with self.subTest(size=size):
                result = parse_chunks(chunks(data, size))
                self.assertEqual(result.errors, [])
                self.assertEqual([c.uid for c in result.cards], ['one', 'two'])
                self.assertEqual(names(result.cards[0], 'NOTE')[0].value, 'multi spaceand tab')
                self.assertEqual(names(result.cards[0], 'FN')[0].value, 'Zoë 🌿')

    def test_quoted_parameters_groups_and_structured_escapes(self):
        data = framed('BEGIN:VCARD', 'uid:x', 'rev:2',
                      'item1.EMAIL;TYPE="work,team",home;LABEL="desk:west;floor":a@example.test',
                      r'N:Smith\;Jones;Alice\,Ann;;Dr.;',
                      r'NOTE:Line one\nLine two\\tail\,x\;y', 'END:VCARD')
        result = parse_chunks([data])
        self.assertFalse(result.errors)
        email = names(result.cards[0], 'EMAIL')[0]
        self.assertEqual(email.group, 'item1')
        self.assertEqual(email.params, {'TYPE': ('work,team', 'home'), 'LABEL': ('desk:west;floor',)})
        self.assertEqual(email.value, 'a@example.test')
        self.assertEqual(names(result.cards[0], 'N')[0].value, ('Smith;Jones', 'Alice,Ann', '', 'Dr.', ''))
        self.assertEqual(names(result.cards[0], 'NOTE')[0].value, 'Line one\nLine two\\tail,x;y')

    def test_transfer_encoding_before_text_unescape(self):
        encoded = base64.b64encode('Ola\\nMálaga'.encode()).decode()
        data = framed('BEGIN:VCARD', 'UID:enc', 'REV:1',
                      'NOTE;ENCODING=BASE64:' + encoded,
                      'FN;ENCODING=QUOTED-PRINTABLE:Jos=C3=A9', 'END:VCARD')
        result = parse_chunks(chunks(data, 3))
        self.assertFalse(result.errors)
        self.assertEqual(names(result.cards[0], 'NOTE')[0].value, 'Ola\nMálaga')
        self.assertEqual(names(result.cards[0], 'FN')[0].value, 'José')
        self.assertTrue(all('ENCODING' not in p.params for p in result.cards[0].properties))

    def test_bad_record_is_skipped_and_next_survives(self):
        cases = [
            ['UID:x', 'REV:0', 'oops'], ['UID:x', 'REV:bad'],
            ['UID:x', 'UID:y', 'REV:0'], ['UID:x', 'REV:0', r'NOTE:bad\q'],
            ['UID:x', 'REV:0', 'FN;TYPE="not closed:bad'],
            ['UID:x', 'REV:0', 'FN;ENCODING=BASE64:!!!'],
            ['UID:x', 'REV:0', 'FN;ENCODING=QUOTED-PRINTABLE:bad=Q1'],
            ['UID:x', 'REV:0', 'STATUS:DELETED', 'STATUS:ACTIVE'],
        ]
        for bad in cases:
            with self.subTest(bad=bad):
                data = framed('BEGIN:VCARD', *bad, 'END:VCARD',
                              'BEGIN:VCARD', 'UID:good', 'REV:9', 'END:VCARD')
                result = parse_chunks(chunks(data, 1))
                self.assertTrue(result.errors)
                self.assertEqual([c.uid for c in result.cards], ['good'])

    def test_recovery_nested_begin_and_invalid_physical_line(self):
        data = (b'BEGIN:VCARD\r\nUID:incomplete\r\nBEGIN:VCARD\r\nUID:bad\r\n'
                b'REV:1\r\nFN:\xff\r\nEND:VCARD\r\nBEGIN:VCARD\r\n'
                b'UID:good\r\nREV:2\r\nEND:VCARD\r\n')
        result = parse_chunks(chunks(data, 5))
        self.assertGreaterEqual(len(result.errors), 2)
        self.assertEqual([c.uid for c in result.cards], ['good'])
        self.assertTrue(parse_chunks([b'BEGIN:VCARD\nUID:x\n']).errors)
        self.assertTrue(parse_chunks([b'BEGIN:VCARD\r\nUID:x']).errors)

    def test_writer_canonical_roundtrip_and_utf8_fold(self):
        source = framed('BEGIN:VCARD', 'UID:long', 'REV:2',
                        'z.EMAIL;TYPE="a,b",home:hello@example.test',
                        r'N:A\;B;C\,D;;;', 'FN:' + '🌿é' * 70,
                        r'NOTE:a\nback\\slash', 'END:VCARD')
        card = parse_chunks(chunks(source, 4)).cards[0]
        output = write_cards([card])
        self.assertTrue(output.endswith(b'\r\n'))
        self.assertTrue(all(len(line) <= 75 for line in output.split(b'\r\n')))
        self.assertIn(b'\r\n ', output)
        result = parse_chunks(chunks(output, 1))
        self.assertFalse(result.errors)
        self.assertEqual(result.cards[0].uid, card.uid)
        self.assertEqual(sorted((p.name, p.value) for p in result.cards[0].properties),
                         sorted((p.name, p.value) for p in card.properties))
        self.assertEqual(write_cards(result.cards), output)
        self.assertEqual(write_cards([]), b'')

    def test_unicode_folding_is_a_byte_limit_even_without_parser(self):
        card = Card([Property('UID', 'fold'), Property('REV', '1'), Property('FN', 'é' * 80)])
        output = write_cards([card])
        self.assertTrue(all(len(line) <= 75 for line in output.split(b'\r\n')))
        for line in output.split(b'\r\n'):
            line.decode('utf-8')
        self.assertEqual(parse_chunks([output]).cards[0].one('FN'), 'é' * 80)

    def test_address_and_repeated_properties_roundtrip(self):
        source = framed('BEGIN:VCARD', 'UID:address', 'REV:12',
                        r'ADR:;;42 Example\; West;Town;;A\,B;Country',
                        'TEL;TYPE=work:123', 'TEL;TYPE=home:456', 'END:VCARD')
        first = parse_chunks([source])
        self.assertFalse(first.errors)
        self.assertEqual(names(first.cards[0], 'ADR')[0].value,
                         ('', '', '42 Example; West', 'Town', '', 'A,B', 'Country'))
        result = parse_chunks([write_cards(first.cards)])
        self.assertFalse(result.errors)
        self.assertEqual([p.value for p in names(result.cards[0], 'TEL')], ['123', '456'])

    def test_random_chunks_produce_identical_records(self):
        source = framed('BEGIN:VCARD', 'UID:u', 'REV:10', 'FN:Émile', 'END:VCARD')
        rng = random.Random(831)
        expected = parse_chunks([source])
        for _ in range(30):
            blocks, pos = [], 0
            while pos < len(source):
                n = rng.randint(1, 9)
                blocks.append(source[pos:pos+n]); pos += n
            got = parse_chunks(blocks)
            self.assertEqual(got.cards, expected.cards)
            self.assertEqual(got.errors, expected.errors)
