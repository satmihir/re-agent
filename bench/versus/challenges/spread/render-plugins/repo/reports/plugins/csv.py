"""Comma-separated download for spreadsheets."""
import csv
import io


def render(columns, rows):
    stream = io.StringIO(newline='')
    writer = csv.writer(stream, lineterminator='\n')
    writer.writerow([c['key'] for c in columns])
    for row in rows:
        writer.writerow([row.get(c['key'], '') for c in columns])
    return stream.getvalue()
