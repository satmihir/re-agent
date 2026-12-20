"""Array of objects for API consumers."""
import json


def render(columns, rows):
    records = [{c['key']: row.get(c['key'], '') for c in columns} for row in rows]
    return json.dumps(records, ensure_ascii=False) + '\n'
