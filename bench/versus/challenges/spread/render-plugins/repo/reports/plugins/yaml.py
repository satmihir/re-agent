"""A YAML subset using JSON-quoted scalars (valid YAML 1.2)."""
import json


def scalar(value):
    return json.dumps(str(value), ensure_ascii=False)


def render(columns, rows):
    if not rows:
        return '[]\n'
    lines = []
    for row in rows:
        for i, c in enumerate(columns):
            prefix = '- ' if i == 0 else '  '
            lines.append(prefix + scalar(c['key']) + ': ' + scalar(row.get(c['key'], '')))
    return '\n'.join(lines) + '\n'
