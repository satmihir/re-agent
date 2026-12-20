"""Canonical serialization with UTF-8 byte-aware physical line folding."""
from .model import STRUCTURED


def escape_value(value):
    return value.replace('\\', '\\\\').replace('\n', '\\n').replace(';', '\\;').replace(',', '\\,')


def param_value(value):
    if any(ch in value for ch in ':;,') or not value:
        return '"' + value + '"'
    return value


def render_property(prop):
    head = (prop.group + '.' if prop.group else '') + prop.name.upper()
    for key in sorted(prop.params):
        values = ','.join(param_value(v) for v in prop.params[key])
        head += ';' + key.upper() + '=' + values
    if prop.name in STRUCTURED:
        value = ';'.join(escape_value(v) for v in prop.value)
    else:
        value = escape_value(prop.value)
    return head + ':' + value


def fold(line, limit=75):
    output, segment, size = [], '', 0
    for char in line:
        n = 1
        if size + n > limit:
            output.append(segment)
            segment, size = ' ', 1
        segment += char
        size += n
    output.append(segment)
    return '\r\n'.join(output)


def write_cards(cards):
    lines = []
    for card in cards:
        card.validate()
        lines.append('BEGIN:VCARD')
        props = sorted(card.properties, key=lambda p: (p.group, p.name))
        lines.extend(fold(render_property(p)) for p in props)
        lines.append('END:VCARD')
    return ('\r\n'.join(lines) + ('\r\n' if lines else '')).encode('utf-8')
