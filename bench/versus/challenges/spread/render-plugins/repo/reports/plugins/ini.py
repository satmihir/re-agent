"""INI-style sections, one per report row."""


def render(columns, rows):
    lines = []
    for i, row in enumerate(rows, 1):
        lines.append('[row' + str(i) + ']')
        for c in columns:
            lines.append(c['key'] + ' = ' + str(row.get(c['key'], '')).replace('\n', '\\n'))
    return '\n'.join(lines) + ('\n' if lines else '')
