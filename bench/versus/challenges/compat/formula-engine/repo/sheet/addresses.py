"""A1-style addresses and relative reference translation."""
import re

PATTERN = r'\$?[A-Za-z]{1,2}\$?[1-9][0-9]{0,3}'
ADDRESS = re.compile(r'^(\$?)([A-Za-z]{1,2})(\$?)([1-9][0-9]{0,3})$')


def decode(address):
    match = ADDRESS.fullmatch(address) if isinstance(address, str) else None
    if not match:
        raise ValueError(f'invalid address: {address}')
    col = 0
    for char in match.group(2).upper():
        col = col * 26 + ord(char) - ord('A') + 1
    return col, int(match.group(4)), bool(match.group(1)), bool(match.group(3))


def encode(col, row, fixed_col=False, fixed_row=False):
    if not (1 <= col <= 702 and 1 <= row <= 9999):
        raise ValueError('reference outside sheet')
    chars = ''
    while col:
        col, digit = divmod(col - 1, 26)
        chars = chr(65 + digit) + chars
    return f'{"$" if fixed_col else ""}{chars}{"$" if fixed_row else ""}{row}'


def canonical(address):
    col, row, _, _ = decode(address)
    return encode(col, row)


def shift(ref, dc, dr):
    col, row, fixed_col, fixed_row = decode(ref)
    return encode(col if fixed_col else col + dc, row if fixed_row else row + dr,
                  fixed_col, fixed_row)


def rectangle(start, end):
    c1, r1, _, _ = decode(start)
    c2, r2, _, _ = decode(end)
    for row in range(min(r1, r2), max(r1, r2) + 1):
        for col in range(min(c1, c2), max(c1, c2) + 1):
            yield encode(col, row)
