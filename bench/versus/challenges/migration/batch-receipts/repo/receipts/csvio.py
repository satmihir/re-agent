"""Read files produced by the invoice desk's CSV export."""
import csv
import io
from .schema import FIELDS


def read(text):
    reader = csv.DictReader(io.StringIO(text, newline=''), strict=True)
    if reader.fieldnames != list(FIELDS):
        raise ValueError('invalid CSV header')
    rows = []
    try:
        for row in reader:
            if None in row or any(value is None for value in row.values()):
                raise ValueError('invalid CSV row')
            rows.append({key: value.strip() for key, value in row.items()})
    except csv.Error as exc:
        raise ValueError('invalid CSV') from exc
    return rows
