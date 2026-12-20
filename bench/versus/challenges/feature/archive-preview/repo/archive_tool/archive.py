"""Create a ZIP snapshot from a directory."""
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

from .inventory import inventory


def create_archive(source, destination):
    root = Path(source).resolve()
    output = Path(destination).resolve()
    if output == root or root in output.parents:
        raise ValueError('archive destination must be outside the source directory')
    files = inventory(root)
    output.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(output, 'w', compression=ZIP_DEFLATED) as archive:
        for item in files:
            archive.write(root / item['path'], item['path'])
    return {'files': files, 'total_bytes': sum(item['size'] for item in files)}
