"""Last catalog row wins; the first occurrence establishes display order."""
from .models import item


def reconcile(rows):
    result = {}
    for raw in rows:
        row = item(raw)
        result[row['id']] = row
    return list(result.values())
