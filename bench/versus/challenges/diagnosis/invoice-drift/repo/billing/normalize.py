"""Translate partner line records into the billing model."""
from decimal import Decimal


def normalize_invoice(document):
    lines = []
    for row in document['items']:
        quantity = Decimal(str(row['quantity']))
        if row['type'] == 'return':
            quantity = -quantity
        elif row['type'] != 'sale':
            raise ValueError('unknown item type')
        lines.append({'sku': row['sku'], 'quantity': quantity,
                      'unit_price': Decimal(str(row['unit_price']))})
    return {'number': document['number'], 'lines': lines,
            'discount_percent': Decimal(str(document.get('discount_percent', 0))),
            'partner_total': Decimal(str(document['partner_total']))}
