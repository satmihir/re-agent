"""HTML table suitable for embedding in a dashboard."""
from html import escape


def render(columns, rows):
    headings = ''.join('<th>' + escape(str(c['key'])) + '</th>' for c in columns)
    body = ''.join('<tr>' + ''.join('<td>' + escape(str(row.get(c['key'], ''))) + '</td>' for c in columns) + '</tr>' for row in rows)
    return '<table><thead><tr>' + headings + '</tr></thead><tbody>' + body + '</tbody></table>\n'
