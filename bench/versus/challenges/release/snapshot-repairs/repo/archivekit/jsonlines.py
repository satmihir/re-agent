"""Streaming-compatible newline-delimited revision interchange."""
import json
from pathlib import Path
from .models import records


def read_jsonl(path):
    values = []
    with Path(path).open(encoding='utf-8') as stream:
        for number, line in enumerate(stream, 1):
            if not line.strip():
                continue
            try:
                values.append(json.loads(line))
            except ValueError as exc:
                raise ValueError(f'invalid JSON on line {number}') from exc
    return records(values)


def write_jsonl(path, values):
    validated = records(values)
    text = ''.join(json.dumps(v, ensure_ascii=False, sort_keys=True,
                              separators=(',', ':'), allow_nan=False) + '\n'
                   for v in validated)
    Path(path).write_text(text, encoding='utf-8')
