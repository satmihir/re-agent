"""Validate source rows before they enter the stores."""
from .keys import item_key


def _number(value, field):
    if isinstance(value, bool) or not isinstance(value, int) or value < 0:
        raise ValueError(field + ' must be a non-negative integer')
    return value


def item(row):
    key = item_key(row['id'])
    name = row['name']
    if not isinstance(name, str) or not name.strip():
        raise ValueError('name required')
    return {'id': key, 'name': name,
            'price_cents': _number(row['price_cents'], 'price_cents'),
            'stock': _number(row['stock'], 'stock')}
