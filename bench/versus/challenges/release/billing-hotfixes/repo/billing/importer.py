"""Import a CSV export from the order desk into immutable invoices.

The interchange is one line per item.  Header names are fixed so that a
misspelled currency or quantity column never quietly becomes a zero charge.
Rows may be interleaved by invoice id, but their customer and date must agree.
"""

import csv
import io
from collections import OrderedDict
from .models import Invoice, Line
from .money import parse_money

COLUMNS = ('invoice_id', 'customer', 'issued', 'line_id', 'description',
           'quantity', 'unit_price', 'taxable')


def _quantity(value, row_number):
    if not value.isascii() or not value.isdigit() or value.startswith('0'):
        raise ValueError(f'row {row_number}: invalid quantity')
    return int(value)


def _taxable(value, row_number):
    if value == 'yes':
        return True
    if value == 'no':
        return False
    raise ValueError(f'row {row_number}: taxable must be yes or no')


def read_invoices(text):
    if not isinstance(text, str):
        raise ValueError('CSV text required')
    reader = csv.DictReader(io.StringIO(text, newline=''))
    if tuple(reader.fieldnames or ()) != COLUMNS:
        raise ValueError('unexpected CSV header')
    grouped = OrderedDict()
    try:
        for row_number, row in enumerate(reader, start=2):
            if None in row or any(value is None for value in row.values()):
                raise ValueError(f'row {row_number}: wrong column count')
            invoice_id = row['invoice_id']
            signature = (row['customer'], row['issued'])
            if invoice_id not in grouped:
                grouped[invoice_id] = {'signature': signature, 'lines': []}
            elif grouped[invoice_id]['signature'] != signature:
                raise ValueError(f'row {row_number}: inconsistent invoice header')
            price = parse_money(row['unit_price'])
            line = Line(row['line_id'], row['description'],
                        _quantity(row['quantity'], row_number), price,
                        _taxable(row['taxable'], row_number))
            grouped[invoice_id]['lines'].append(line)
    except csv.Error as exc:
        raise ValueError('malformed CSV') from exc
    return [Invoice(invoice_id, value['signature'][0], value['signature'][1],
                    tuple(value['lines'])) for invoice_id, value in grouped.items()]


def write_invoices(invoices):
    stream = io.StringIO(newline='')
    writer = csv.DictWriter(stream, fieldnames=COLUMNS, lineterminator='\n')
    writer.writeheader()
    from .money import format_money
    for invoice in invoices:
        if not isinstance(invoice, Invoice):
            raise ValueError('expected invoice')
        for line in invoice.lines:
            writer.writerow({'invoice_id': invoice.id, 'customer': invoice.customer,
                             'issued': invoice.issued, 'line_id': line.id,
                             'description': line.description, 'quantity': line.quantity,
                             'unit_price': format_money(line.unit_cents),
                             'taxable': 'yes' if line.taxable else 'no'})
    return stream.getvalue()
