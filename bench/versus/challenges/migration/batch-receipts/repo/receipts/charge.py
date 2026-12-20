"""Build and post one invoice using the configured tax and credit rules."""
from . import credits, customers, invoices, tax


def post(state, record):
    customers.balance(state.customers, record['customer'])
    invoices.ensure_unused(state.invoices, record['invoice'])
    gross = record['subtotal_cents'] + tax.tax_cents(record['subtotal_cents'], record['rate_bps'])
    credit = credits.apply(state.customers, record['customer'], gross)
    return invoices.post(state.invoices, record['invoice'], record['customer'], gross, credit)
