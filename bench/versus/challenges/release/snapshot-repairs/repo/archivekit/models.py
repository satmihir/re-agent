"""Validation shared by SDK, JSONL, bundle, and local storage."""
import json
import re

_NAME = re.compile(r'^[A-Za-z0-9_-]{1,80}$')


def name(value):
    if not isinstance(value, str) or not _NAME.fullmatch(value):
        raise ValueError('invalid record id')
    return value


def integer(value, field, minimum=0):
    if type(value) is not int or value < minimum:
        raise ValueError('invalid ' + field)
    return value


def json_object(value, field):
    if not isinstance(value, dict):
        raise ValueError('invalid ' + field)
    try:
        json.dumps(value, allow_nan=False)
    except (ValueError, TypeError):
        raise ValueError('invalid ' + field) from None
    return value


def record(value):
    """Check a revision envelope without changing its values."""
    if value is None:
        return None
    if not isinstance(value, dict) or set(value) != {'id', 'revision', 'time', 'data', 'metadata'}:
        raise ValueError('invalid record')
    name(value['id'])
    integer(value['revision'], 'revision', 1)
    integer(value['time'], 'time')
    json_object(value['data'], 'data')
    json_object(value['metadata'], 'metadata')
    return value


def records(values):
    if not isinstance(values, list):
        raise ValueError('expected list of records')
    return [record(value) for value in values]
