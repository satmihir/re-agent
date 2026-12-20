"""Legacy all-or-nothing import transaction."""
from . import charge, journal, receipt, schema


def import_rows(state, rows):
    candidate = state.clone()
    posted = []
    for row in rows:
        data = schema.parse(row)
        posted.append(charge.post(candidate, data))
    summary = receipt.summary(posted)
    journal.append(candidate.events, summary)
    state.customers = candidate.customers
    state.invoices = candidate.invoices
    state.events = candidate.events
    return summary
