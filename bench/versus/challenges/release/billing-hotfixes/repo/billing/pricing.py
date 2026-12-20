"""Turn invoice inputs into a reproducible quote.

Credits are allocated before calculating tax; adjustments are applied after tax
and may represent a previously negotiated credit.  The result contains line
breakdown and summary values in cents so a support agent can reconcile it.
"""

from .allocation import allocate_lines
from .discounts import discount_for
from .models import Invoice
from .money import percent
from .validation import integer


def quote(invoice, tiers=(), tax_basis_points=0):
    if not isinstance(invoice, Invoice):
        raise ValueError('expected Invoice')
    integer(tax_basis_points, 'tax basis points', 0, 10000)
    gross = sum(line.gross for line in invoice.lines)
    discount = discount_for(gross, tiers)
    shares = allocate_lines(discount['cents'], invoice.lines)
    lines = []
    for line in invoice.lines:
        net = line.gross - shares[line.id]
        tax = percent(net, tax_basis_points) if line.taxable else 0
        lines.append({'id': line.id, 'gross_cents': line.gross,
                      'discount_cents': shares[line.id],
                      'net_cents': net, 'tax_cents': tax})
    tax_total = sum(item['tax_cents'] for item in lines)
    net_total = gross - discount['cents']
    balance = net_total + tax_total + invoice.adjustment_cents
    return {'invoice_id': invoice.id, 'customer': invoice.customer,
            'issued': invoice.issued, 'tier': discount['tier'],
            'gross_cents': gross, 'discount_cents': discount['cents'],
            'net_cents': net_total, 'tax_cents': tax_total,
            'adjustment_cents': invoice.adjustment_cents,
            'total_cents': max(0, balance), 'lines': lines}


def credit_tax(taxable_credit_cents, tax_basis_points):
    """Tax correction for a negative taxable amount on a credit memo."""
    integer(taxable_credit_cents, 'taxable credit')
    if taxable_credit_cents > 0:
        raise ValueError('credit must not be positive')
    return percent(taxable_credit_cents, tax_basis_points)
