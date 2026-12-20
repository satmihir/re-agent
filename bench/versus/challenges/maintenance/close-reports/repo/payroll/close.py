"""Assemble the payroll ledger from a close batch.

Each input employee contains the parameters for one biweekly run. Intermediate
pay components are rounded before the next stage, as in the ledger export.
"""
from .money import decimal, cents, text
from .salary import salary_pay
from .hours import hourly_pay
from .tax import withholding
from .deductions import benefit
from .garnishment import garnishment
from .travel import reimbursement
from .stipend import stipend
from .quarter import summarize


def employee_close(row):
    if row['kind'] == 'salary':
        base = salary_pay(row['annual'], row['paid_days'], row['period_days'])
    else:
        # Overtime is assessed independently for each workweek.
        base = sum((hourly_pay(row['rate'], m) for m in row['weeks']), decimal(0))
    base = cents(base)
    grant = row.get('stipend', {})
    extra = cents(stipend(grant.get('monthly', 0), grant.get('active_periods', 0), grant.get('month_periods', 1)))
    gross = base + extra
    plan = row.get('benefit', 0)
    pre_tax = benefit(gross, plan)
    taxable = gross - pre_tax
    policy = row['tax']
    tax = withholding(taxable, policy['previous'], policy['cap'], policy['rate'])
    disposable = taxable - tax
    order = row.get('order', {})
    withheld = garnishment(disposable, order.get('requested', 0), order.get('limit_rate', 0), order.get('protected', 0))
    trip = row.get('travel', {})
    travel = cents(reimbursement(trip.get('miles', 0), trip.get('rate', 0), trip.get('advance', 0)))
    return {'employee': row['employee'], 'base': text(base), 'stipend': text(extra),
            'gross': text(gross), 'benefit': text(pre_tax), 'taxable': text(taxable),
            'tax': text(tax), 'garnishment': text(withheld), 'travel': text(travel),
            'net': text(disposable - withheld + travel)}


def close_batch(batch):
    return {'payments': [employee_close(row) for row in batch['employees']],
            'quarter': summarize(batch.get('ledger', []), batch['quarter'])}
