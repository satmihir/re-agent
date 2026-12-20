"""XML report with field names stored in attributes."""
from xml.sax.saxutils import escape, quoteattr


def render(columns, rows):
    lines = ['<report>']
    for row in rows:
        lines.append('  <row>')
        for c in columns:
            lines.append('    <field name=' + quoteattr(c['key']) + '>' + escape(str(row.get(c['key'], ''))) + '</field>')
        lines.append('  </row>')
    return '\n'.join(lines + ['</report>', ''])
