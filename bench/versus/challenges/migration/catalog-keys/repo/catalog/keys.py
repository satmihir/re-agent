"""Identifiers printed on warehouse labels."""
import re

PART = re.compile(r'[A-Za-z0-9_-]+\Z', re.ASCII)


def item_key(value):
    if not isinstance(value, str) or not PART.fullmatch(value):
        raise ValueError('invalid item id')
    return value
