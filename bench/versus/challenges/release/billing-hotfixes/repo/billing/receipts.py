"""Receipt history and outstanding amounts for one invoice.

The receipt view is intentionally a projection: it never alters the ledger.
It combines the priced invoice with capture/refund activity, preserving event
identity so an operator can trace the amount printed on a customer receipt.
"""

from .models import Invoice
from .money import format_money
from .pricing import quote
from .validation import identifier


def receipt(invoice, ledger, tiers=(), tax_basis_points=0):
    if not isinstance(invoice, Invoice):
        raise ValueError('expected Invoice')
    priced = quote(invoice, tiers, tax_basis_points)
    snapshot = ledger.snapshot()
    payments = [row for row in snapshot['payments'] if row['invoice_id'] == invoice.id]
    payment_ids = {row['id'] for row in payments}
    refunds = [row for row in snapshot['refunds'] if row['payment_id'] in payment_ids]
    events = []
    for payment in payments:
        events.append({'date': payment['date'], 'kind': 'capture', 'id': payment['id'],
                       'payment_id': payment['id'], 'amount_cents': payment['amount_cents']})
    for item in refunds:
        events.append({'date': item['date'], 'kind': 'refund', 'id': item['id'],
                       'payment_id': item['payment_id'], 'amount_cents': item['amount_cents']})
    events.sort(key=lambda item: (item['date'], item['kind'], item['id']))
    captured = sum(item['amount_cents'] for item in payments)
    refunded = sum(item['amount_cents'] for item in refunds)
    return {'invoice_id': invoice.id, 'customer': invoice.customer,
            'issued': invoice.issued, 'total_cents': priced['total_cents'],
            'captured_cents': captured, 'refunded_cents': refunded,
            'due_cents': priced['total_cents'] - captured + refunded,
            'events': events}


def event_for(report, event_id):
    """Return a copy of the matching event for support's audit screen."""
    identifier(event_id, 'event id')
    matches = [event for event in report['events'] if event['id'] == event_id]
    if len(matches) != 1:
        raise ValueError('event not uniquely found')
    return dict(matches[0])


def receipt_text(report):
    lines = [f"Receipt: {report['invoice_id']} ({report['customer']})",
             f"Issued: {report['issued']}",
             f"Invoice: {format_money(report['total_cents'])}"]
    for event in report['events']:
        lines.append(f"{event['date']} {event['kind']} {event['id']} "
                     f"{format_money(event['amount_cents'])}")
    lines.extend([f"Captured: {format_money(report['captured_cents'])}",
                  f"Refunded: {format_money(report['refunded_cents'])}",
                  f"Due: {format_money(report['due_cents'])}"])
    return '\n'.join(lines) + '\n'
