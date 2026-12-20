"""One JSON object per line, for streaming consumers."""
import json


def render(columns, rows):
    return ''.join(json.dumps({c['key']: row.get(c['key'], '') for c in columns}, ensure_ascii=False) + '\n' for row in rows)
