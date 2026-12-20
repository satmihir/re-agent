"""Property header, parameter and value parsing for the documented subset."""
import base64
import binascii
import quopri
import re

from .model import Property, STRUCTURED

TOKEN = re.compile(r'^[A-Za-z0-9-]+$')


def split_quoted(text, delimiter):
    parts, start, quoted = [], 0, False
    for i, ch in enumerate(text):
        if ch == '"':
            quoted = not quoted
        elif ch == delimiter and not quoted:
            parts.append(text[start:i]); start = i + 1
    if quoted:
        raise ValueError('unclosed parameter quote')
    parts.append(text[start:])
    return parts


def split_content(line):
    if ':' not in line:
        raise ValueError('missing property colon')
    return line.split(':', 1)


def parse_header(header):
    sections = header.split(';')
    identity = sections[0].split('.')
    if len(identity) == 1:
        group, name = '', identity[0]
    elif len(identity) == 2:
        group, name = identity
        if not group:
            raise ValueError('invalid group')
    else:
        raise ValueError('invalid group')
    if not TOKEN.fullmatch(name) or (group and not TOKEN.fullmatch(group)):
        raise ValueError('invalid property name')
    params = {}
    for section in sections[1:]:
        if '=' not in section:
            raise ValueError('parameter needs a value')
        key, value = section.split('=', 1)
        key = key.upper()
        if not TOKEN.fullmatch(key) or key in params:
            raise ValueError('invalid or duplicate parameter')
        values = []
        for part in value.split(','):
            if part.startswith('"') and part.endswith('"') and len(part) >= 2:
                part = part[1:-1]
            elif '"' in part or not part:
                raise ValueError('invalid parameter value')
            values.append(part)
        params[key] = tuple(values)
    return group, name.upper(), params


def decode_transfer(value, params):
    encoding = params.pop('ENCODING', ('TEXT',))
    if len(encoding) != 1:
        raise ValueError('invalid encoding')
    encoding = encoding[0].upper()
    try:
        if encoding == 'BASE64':
            return base64.b64decode(value, validate=True).decode('latin-1')
        if encoding == 'QUOTED-PRINTABLE':
            if re.search(r'=(?![0-9A-Fa-f]{2})', value):
                raise ValueError('bad quoted-printable')
            return quopri.decodestring(value.encode('ascii')).decode('latin-1')
        if encoding != 'TEXT':
            raise ValueError('unsupported encoding')
        return value
    except (binascii.Error, UnicodeError) as exc:
        raise ValueError('invalid encoded value') from exc


def split_value(value, structured):
    parts, buf, i = [], [], 0
    while i < len(value):
        ch = value[i]
        if ch == '\\':
            i += 1
            if i == len(value):
                raise ValueError('trailing escape')
            escaped = value[i]
            if escaped in 'nN':
                buf.append('\n')
            elif escaped in '\\,;':
                buf.append(escaped)
            else:
                raise ValueError('invalid escape')
        elif ch == ';' and structured:
            parts.append(''.join(buf)); buf = []
        else:
            buf.append(ch)
        i += 1
    parts.append(''.join(buf))
    return tuple(parts) if structured else parts[0]


def parse_property(line):
    header, value = split_content(line)
    group, name, params = parse_header(header)
    value = decode_transfer(value, params)
    return Property(name, split_value(value, name in STRUCTURED), group, params)
