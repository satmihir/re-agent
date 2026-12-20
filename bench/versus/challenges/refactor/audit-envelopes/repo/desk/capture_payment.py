"""Capture a payment against a pending invoice, in integer cents."""


def capture_payment(invoices, sink, actor, invoice_id, cents):
    invoice = invoices[invoice_id]
    if cents <= 0 or cents > invoice['due']:
        raise ValueError('invalid capture')
    invoice['due'] -= cents
    invoice['paid'] += cents
    sink.record(actor, 'payment.captured', f'invoice:{invoice_id}', {'cents': cents, 'due': invoice['due']})
    return invoice['due']
