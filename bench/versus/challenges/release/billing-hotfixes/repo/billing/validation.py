"""Validation shared by the public service boundaries.

Keep parsing separate from monetary calculations: it is important that batch
imports reject an entire document before anyone persists partial invoice data.
"""

from datetime import date, datetime
import re

_IDENTIFIER = re.compile(r'^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$')
_DATE = re.compile(r'^\d{4}-\d{2}-\d{2}$')


def identifier(value, field='identifier'):
    if not isinstance(value, str) or not _IDENTIFIER.fullmatch(value):
        raise ValueError(f'invalid {field}')
    return value


def text(value, field='text', maximum=200):
    if not isinstance(value, str) or not value.strip() or len(value) > maximum:
        raise ValueError(f'invalid {field}')
    return value


def integer(value, field='number', minimum=None, maximum=None):
    # bool is a subclass of int in Python but is never an amount or a count.
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError(f'invalid {field}')
    if minimum is not None and value < minimum:
        raise ValueError(f'{field} below minimum')
    if maximum is not None and value > maximum:
        raise ValueError(f'{field} above maximum')
    return value


def boolean(value, field='flag'):
    if not isinstance(value, bool):
        raise ValueError(f'invalid {field}')
    return value


def calendar_date(value, field='date'):
    if not isinstance(value, str) or not _DATE.fullmatch(value):
        raise ValueError(f'invalid {field}')
    try:
        parsed = date.fromisoformat(value)
    except ValueError as exc:
        raise ValueError(f'invalid {field}') from exc
    if parsed.isoformat() != value:
        raise ValueError(f'invalid {field}')
    return parsed


def timestamp(value, field='timestamp'):
    if not isinstance(value, str):
        raise ValueError(f'invalid {field}')
    try:
        result = datetime.fromisoformat(value)
    except ValueError as exc:
        raise ValueError(f'invalid {field}') from exc
    if result.tzinfo is not None or result.microsecond:
        raise ValueError(f'{field} must be local to the settlement clock')
    if result.isoformat(timespec='seconds') != value:
        raise ValueError(f'invalid {field}')
    return result


def string_map(value, field='metadata'):
    if not isinstance(value, dict):
        raise ValueError(f'invalid {field}')
    result = {}
    for key, item in value.items():
        text(key, f'{field} key', 64)
        if not isinstance(item, str) or len(item) > 500:
            raise ValueError(f'invalid {field} value')
        result[key] = item
    return result
