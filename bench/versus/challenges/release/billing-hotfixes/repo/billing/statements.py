"""Customer statement aggregation over issued invoices and collection events."""

from .validation import calendar_date, identifier, integer


def _validate_window(start, end):
    first = calendar_date(start, 'statement start')
    last = calendar_date(end, 'statement end')
    if first >= last:
        raise ValueError('statement end must follow start')


def _event(record, kind):
    if not isinstance(record, dict):
        raise ValueError(f'invalid {kind}')
    try:
        identifier(record['id'], f'{kind} id')
        identifier(record['customer'], 'customer')
        calendar_date(record['date'])
        integer(record['amount_cents'], 'amount cents')
    except KeyError as exc:
        raise ValueError(f'missing {kind} field') from exc
    return record


def statement(customer, start, end, invoices, payments=(), refunds=()):
    """Summarize activity on dates in [start, end), with net cents due.

    Invoice amounts can be negative for customer credits.  Payments and refunds
    are positive magnitudes.  Every included row is returned in date/id order;
    payment activity and invoice activity need not occur on the same day.
    """
    identifier(customer, 'customer')
    _validate_window(start, end)
    result = {'customer': customer, 'start': start, 'end': end,
              'invoices': [], 'payments': [], 'refunds': []}
    for kind, source in [('invoices', invoices), ('payments', payments), ('refunds', refunds)]:
        seen = set()
        for raw in source:
            record = _event(raw, kind)
            if record['id'] in seen:
                raise ValueError(f'duplicate {kind} id')
            seen.add(record['id'])
            if record['customer'] == customer and start <= record['date'] <= end:
                result[kind].append(dict(record))
        result[kind].sort(key=lambda item: (item['date'], item['id']))
    result['invoiced_cents'] = sum(item['amount_cents'] for item in result['invoices'])
    result['paid_cents'] = sum(item['amount_cents'] for item in result['payments'])
    result['refunded_cents'] = sum(item['amount_cents'] for item in result['refunds'])
    result['due_cents'] = result['invoiced_cents'] - result['paid_cents'] + result['refunded_cents']
    return result


def statement_rows(report):
    """Return chronological plain-data rows for CSV/JSON presentation."""
    rows = []
    for kind in ('invoices', 'payments', 'refunds'):
        for item in report[kind]:
            rows.append({'date': item['date'], 'kind': kind[:-1],
                         'id': item['id'], 'amount_cents': item['amount_cents']})
    return sorted(rows, key=lambda row: (row['date'], row['kind'], row['id']))
