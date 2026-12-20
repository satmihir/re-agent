"""Fixed-width records with a single header row."""


def render(columns, rows):
    names = [c['key'] for c in columns]
    widths = [max(12, len(name)) for name in names]
    def line(cells):
        return ''.join(str(value)[:widths[i]].ljust(widths[i]) for i, value in enumerate(cells)) + '\n'
    return line(names) + ''.join(line([row.get(c['key'], '') for c in columns]) for row in rows)
