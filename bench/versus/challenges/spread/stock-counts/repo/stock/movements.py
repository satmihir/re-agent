"""CSV movement interchange. Imports are applied transactionally."""
import csv
import io
from .receiving import receive
from .adjustments import adjust
from .transfer import transfer
from .quantity import integer

FIELDS = ('action', 'warehouse', 'sku', 'quantity', 'destination')


def apply_csv(inventory, text):
    reader = csv.DictReader(io.StringIO(text, newline=''))
    if reader.fieldnames != list(FIELDS):
        raise ValueError('invalid movement header')
    draft = inventory.copy()
    count = 0
    for row in reader:
        action, warehouse, sku, quantity, destination = (row[name] for name in FIELDS)
        if action == 'receive':
            receive(draft, warehouse, sku, quantity)
        elif action == 'adjust':
            adjust(draft, warehouse, sku, quantity)
        elif action == 'transfer':
            transfer(draft, warehouse, destination, sku, quantity)
        else:
            raise ValueError('unknown movement')
        count += 1
    inventory.replace(draft)
    return count


def write_csv(movements):
    stream = io.StringIO(newline='')
    writer = csv.DictWriter(stream, fieldnames=FIELDS, lineterminator='\n')
    writer.writeheader()
    for movement in movements:
        row = dict(movement)
        row['quantity'] = integer(row['quantity'], signed=row['action'] == 'adjust')
        writer.writerow(row)
    return stream.getvalue()
