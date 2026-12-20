"""Incremental framing of UTF-8 CRLF physical lines and unfolding."""
from collections.abc import Iterable, Iterator


def physical_lines(chunks: Iterable[bytes]) -> Iterator[str | ValueError]:
    pending = bytearray()
    for chunk in chunks:
        pending.extend(chunk.decode('utf-8', errors='replace').encode('utf-8'))
        while True:
            pos = pending.find(b'\n')
            if pos < 0:
                break
            raw = bytes(pending[:pos])
            del pending[:pos + 1]
            if not raw.endswith(b'\r'):
                yield ValueError('line does not end in CRLF')
                continue
            try:
                yield raw[:-1].decode('utf-8', 'strict')
            except UnicodeDecodeError:
                yield ValueError('invalid UTF-8')
    if pending:
        yield ValueError('unterminated physical line')


def logical_lines(chunks: Iterable[bytes]) -> Iterator[str | ValueError]:
    current = None
    for line in physical_lines(chunks):
        if isinstance(line, ValueError):
            if current is not None:
                yield current
                current = None
            yield line
        elif line.startswith((' ', '\t')):
            if current is None:
                yield ValueError('orphan continuation')
            else:
                current += line.lstrip()
        else:
            if current is not None:
                yield current
            current = line
    if current is not None:
        yield current
