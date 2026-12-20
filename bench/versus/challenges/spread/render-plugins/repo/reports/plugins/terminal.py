"""Plain aligned table for command-line users."""


def render(columns, rows):
    names = [c['key'] for c in columns]
    values = [[str(row.get(c['key'], '')) for c in columns] for row in rows]
    widths = [max([len(name)] + [len(row[i]) for row in values]) for i, name in enumerate(names)]
    def line(cells):
        return '  '.join(value.ljust(widths[i]) for i, value in enumerate(cells)).rstrip() + '\n'
    return line(names) + line(['-' * width for width in widths]) + ''.join(line(row) for row in values)
