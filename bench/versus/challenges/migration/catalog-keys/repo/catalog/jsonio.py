"""Catalog interchange file: JSON array of rows."""
import json
from .models import item


def read_json(path):
    with open(path, encoding='utf-8') as stream:
        rows = json.load(stream)
    if not isinstance(rows, list):
        raise ValueError('catalog must be an array')
    return [item(row) for row in rows]
