from .money import decimal, cents, text


def summarize(entries, quarter):
    """Sum posted ledger lines for the selected quarter by employee."""
    totals = {}
    for entry in entries:
        if entry['quarter'] != quarter:
            continue
        employee = entry['employee']
        amount = decimal(entry['amount'])
        totals[employee] = totals.get(employee, decimal(0)) + amount
    return {employee: text(cents(value)) for employee, value in sorted(totals.items())}
