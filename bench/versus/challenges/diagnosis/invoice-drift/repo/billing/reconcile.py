"""Compare the imported invoice against our line pricing."""
from decimal import Decimal
from .pricing import line_total


def reconcile(invoice):
    lines = [line_total(line, invoice['discount_percent']) for line in invoice['lines']]
    calculated = sum(lines, Decimal('0.00'))
    return {'number': invoice['number'], 'lines': lines, 'calculated': calculated,
            'partner': invoice['partner_total'], 'difference': calculated - invoice['partner_total']}
