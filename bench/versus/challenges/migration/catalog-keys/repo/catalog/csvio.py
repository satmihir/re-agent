"""Spreadsheet catalog import; integral fields are decimal text."""
import csv
from .models import item


def read_csv(path):
    with open(path, newline='', encoding='utf-8') as stream:
        rows = csv.DictReader(stream)
        return [item({**row, 'price_cents': int(row['price_cents']),
                      'stock': int(row['stock'])}) for row in rows]
