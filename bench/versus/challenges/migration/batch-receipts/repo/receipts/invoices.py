"""Posted invoice store."""


def ensure_unused(invoices, invoice):
    if invoice in invoices:
        raise ValueError('invoice_exists')


def post(invoices, invoice, customer, gross, credit):
    ensure_unused(invoices, invoice)
    record = {'customer': customer, 'gross_cents': gross, 'credit_cents': credit, 'due_cents': gross - credit}
    invoices[invoice] = record
    return record
