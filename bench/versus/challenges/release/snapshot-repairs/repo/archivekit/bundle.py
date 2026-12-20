"""ZIP interchange for support exports and offline transfer."""
import json
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
from .models import records


def export_bundle(path, values):
    validated = records(values)
    body = ''.join(json.dumps(item, ensure_ascii=False, sort_keys=True,
                              separators=(',', ':'), allow_nan=False) + '\n'
                   for item in validated)
    with ZipFile(path, 'w', compression=ZIP_DEFLATED) as archive:
        archive.writestr('records.jsonl', body.encode('utf-8'))


def import_bundle(path):
    values = []
    with ZipFile(path) as archive:
        for member in archive.infolist():
            if member.is_dir():
                continue
            if not member.filename.endswith('.jsonl'):
                continue
            text = archive.read(member).decode('utf-8')
            for line in text.splitlines():
                if line.strip():
                    values.append(json.loads(line))
    return records(values)
