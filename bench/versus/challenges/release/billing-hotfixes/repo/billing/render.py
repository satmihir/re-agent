"""Plain-text and CSV presentation of price and statement results.

Rendering never performs financial arithmetic.  This keeps reports suitable
for comparing against the structured SDK result and for external archiving.
"""

import csv
import io
from .money import format_money
from .statements import statement_rows


def quote_text(result):
    rows = [f"Invoice {result['invoice_id']} for {result['customer']}"]
    for line in result['lines']:
        rows.append(f"  {line['id']}: gross {format_money(line['gross_cents'])}, "
                    f"discount {format_money(line['discount_cents'])}, "
                    f"tax {format_money(line['tax_cents'])}")
    rows.extend([f"Gross: {format_money(result['gross_cents'])}",
                 f"Discount: {format_money(result['discount_cents'])}",
                 f"Tax: {format_money(result['tax_cents'])}",
                 f"Adjustment: {format_money(result['adjustment_cents'])}",
                 f"Total: {format_money(result['total_cents'])}"])
    return '\n'.join(rows) + '\n'


def statement_text(report):
    rows = [f"Statement for {report['customer']}: {report['start']} to {report['end']} (exclusive)"]
    for row in statement_rows(report):
        rows.append(f"{row['date']} {row['kind']} {row['id']} {format_money(row['amount_cents'])}")
    rows.append(f"Due: {format_money(report['due_cents'])}")
    return '\n'.join(rows) + '\n'


def statement_csv(report):
    stream = io.StringIO(newline='')
    writer = csv.DictWriter(stream, fieldnames=['date', 'kind', 'id', 'amount_cents'],
                            lineterminator='\n')
    writer.writeheader()
    writer.writerows(statement_rows(report))
    return stream.getvalue()
