"""Validate legacy account fields before posting."""
from .identity import valid_id
from .money import parse_cents
from .tax import parse_rate

FIELDS = ('key', 'customer', 'invoice', 'subtotal', 'rate_bps')


def parse(row):
    if not isinstance(row, dict) or not valid_id(row.get('customer')) or not valid_id(row.get('invoice')):
        raise ValueError('invalid_fields')
    return {'customer': row['customer'], 'invoice': row['invoice'],
            'subtotal_cents': parse_cents(row.get('subtotal')), 'rate_bps': parse_rate(row.get('rate_bps'))}
