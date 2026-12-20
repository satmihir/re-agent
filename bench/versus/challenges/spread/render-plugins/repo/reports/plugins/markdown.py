"""A compact Markdown table for report descriptions."""


def cell(value):
    return str(value).replace('\\', '\\\\').replace('|', '\\|').replace('\n', '<br>')


def render(columns, rows):
    header = '| ' + ' | '.join(cell(c['key']) for c in columns) + ' |\n'
    divider = '| ' + ' | '.join('---' for c in columns) + ' |\n'
    body = ''.join('| ' + ' | '.join(cell(row.get(c['key'], '')) for c in columns) + ' |\n' for row in rows)
    return header + divider + body
