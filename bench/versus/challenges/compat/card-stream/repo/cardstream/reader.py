"""Recover independent records from the streaming line source."""
from .lines import logical_lines
from .model import Card, ParseResult
from .syntax import parse_property


def parse_chunks(chunks):
    result = ParseResult()
    current = None
    broken = False
    for line in logical_lines(chunks):
        if isinstance(line, ValueError):
            result.errors.append(str(line))
            if current is not None:
                broken = True
            continue
        if line.upper() == 'BEGIN:VCARD':
            if current is not None:
                result.errors.append('nested BEGIN discards incomplete card')
            current, broken = [], False
            continue
        if line.upper() == 'END:VCARD':
            if current is None:
                result.errors.append('END without BEGIN')
                continue
            if not broken:
                card = Card(current)
                try:
                    card.validate()
                except ValueError as exc:
                    result.errors.append(str(exc))
                else:
                    result.cards.append(card)
            if broken:
                break
            current, broken = None, False
            continue
        if current is None:
            result.errors.append('content outside card')
            continue
        if not broken:
            try:
                current.append(parse_property(line))
            except ValueError as exc:
                result.errors.append(str(exc))
                broken = True
    if current is not None:
        result.errors.append('unfinished card')
    return result
