"""Deterministic account and invoice summaries."""
from copy import deepcopy


def balance(state):
    invoices = {key: deepcopy(value) for key, value in sorted(state.invoices.items())}
    report = {'customers': dict(sorted(state.customers.items())), 'invoices': invoices}
    for field in ('gross_cents', 'credit_cents', 'due_cents'):
        report[field] = sum(invoice[field] for invoice in invoices.values())
    return report
