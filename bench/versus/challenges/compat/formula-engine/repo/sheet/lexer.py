"""Tokenization, retaining source locations for formula copying."""
import re
from .addresses import PATTERN

TOKEN = re.compile(
    rf'(?P<space>\s+)|(?P<string>"(?:[^"]|"")*")|'
    rf'(?P<ref>{PATTERN})(?![A-Za-z0-9_])|'
    r'(?P<number>(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+))|'
    r'(?P<ident>[A-Za-z_][A-Za-z_0-9]*)|'
    r'(?P<op><>|<=|>=|[+\-*/=<>():,])'
)


def tokenize(source):
    pos = 0
    tokens = []
    while pos < len(source):
        match = TOKEN.match(source, pos)
        if not match:
            raise ValueError('invalid token')
        if match.lastgroup != 'space':
            tokens.append((match.lastgroup, match.group(), pos, match.end()))
        pos = match.end()
    tokens.append(('eof', '', pos, pos))
    return tokens
