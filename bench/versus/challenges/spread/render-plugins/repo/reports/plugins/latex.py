"""LaTeX tabular for printable reports."""


def escape(value):
    substitutions = {'\\': r'\textbackslash{}', '&': r'\&', '%': r'\%', '_': r'\_', '#': r'\#'}
    return ''.join(substitutions.get(ch, ch) for ch in str(value))


def render(columns, rows):
    lines = [r'\begin{tabular}{' + 'l' * len(columns) + '}']
    lines.append(' & '.join(escape(c['key']) for c in columns) + r' \\')
    lines.extend(' & '.join(escape(row.get(c['key'], '')) for c in columns) + r' \\' for row in rows)
    lines.append(r'\end{tabular}')
    return '\n'.join(lines) + '\n'
