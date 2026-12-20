"""Import order lines for reservation from a JSON array."""
import json
from .keys import item_key


def read_orders(path):
    with open(path, encoding='utf-8') as stream:
        rows = json.load(stream)
    if not isinstance(rows, list):
        raise ValueError('orders must be an array')
    return [{'id': item_key(row['id']), 'quantity': row['quantity']} for row in rows]
