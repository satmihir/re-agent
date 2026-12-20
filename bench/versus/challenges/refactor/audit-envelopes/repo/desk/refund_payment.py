"""Refund an already captured portion of an invoice."""


def refund_payment(invoices, sink, actor, invoice_id, cents):
    invoice = invoices[invoice_id]
    if cents <= 0 or cents > invoice['paid']:
        raise ValueError('invalid refund')
    invoice['paid'] -= cents
    invoice['due'] += cents
    sink.record(actor, 'payment.refunded', f'invoice:{invoice_id}', {'cents': cents, 'due': invoice['due']})
    return invoice['paid']
