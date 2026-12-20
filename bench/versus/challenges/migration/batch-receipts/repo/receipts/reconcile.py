"""Audit that posted invoices agree with their account totals."""


def check(state):
    for invoice in state.invoices.values():
        try:
            gross = invoice['gross_cents']
            credit = invoice['credit_cents']
            due = invoice['due_cents']
            if invoice['customer'] not in state.customers:
                return False
            if any(type(x) is not int or x < 0 for x in (gross, credit, due)) or gross != credit + due:
                return False
        except (KeyError, TypeError):
            return False
    return True
