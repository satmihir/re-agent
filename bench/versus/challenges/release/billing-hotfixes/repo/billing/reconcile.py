"""Accounting review of an archive before a settlement batch is exported.

This module reports discrepancies but never silently repairs historical data.
That distinction matters for older files that may refer to missing invoices or
may contain an overpayment which needs a human decision about future credit.
"""

from .pricing import quote
from .store import Archive
from .validation import integer


def reconcile(archive, tiers=(), tax_basis_points=0):
    if not isinstance(archive, Archive):
        raise ValueError('expected archive')
    integer(tax_basis_points, 'tax basis points', 0, 10000)
    invoices = archive.invoices()
    known = {invoice.id for invoice in invoices}
    ledger = archive.ledger.snapshot()
    unmatched = sorted(payment['id'] for payment in ledger['payments']
                       if payment['invoice_id'] not in known)
    rows = []
    for invoice in invoices:
        result = quote(invoice, tiers, tax_basis_points)
        paid = archive.ledger.invoice_balance(invoice.id)
        due = result['total_cents'] - paid
        rows.append({'invoice_id': invoice.id, 'customer': invoice.customer,
                     'issued': invoice.issued, 'total_cents': result['total_cents'],
                     'paid_cents': paid, 'due_cents': due,
                     'status': 'credit' if due < 0 else 'settled' if due == 0 else 'open'})
    return {'invoices': rows, 'unmatched_payment_ids': unmatched,
            'invoiced_cents': sum(row['total_cents'] for row in rows),
            'paid_cents': sum(row['paid_cents'] for row in rows),
            'due_cents': sum(row['due_cents'] for row in rows)}


def customer_balances(report):
    """Aggregate a reconciliation result, retaining negative account credit."""
    balances = {}
    for row in report['invoices']:
        name = row['customer']
        if name not in balances:
            balances[name] = {'customer': name, 'invoice_count': 0,
                              'invoiced_cents': 0, 'paid_cents': 0, 'due_cents': 0}
        total = balances[name]
        total['invoice_count'] += 1
        total['invoiced_cents'] += row['total_cents']
        total['paid_cents'] += row['paid_cents']
        total['due_cents'] += row['due_cents']
    return [balances[name] for name in sorted(balances)]


def needs_review(report):
    """Provide concise, stable warnings for the settlement operator."""
    warnings = []
    for payment_id in report['unmatched_payment_ids']:
        warnings.append({'kind': 'unmatched_payment', 'id': payment_id})
    for row in report['invoices']:
        if row['status'] == 'credit':
            warnings.append({'kind': 'credit_balance', 'id': row['invoice_id']})
    return warnings
