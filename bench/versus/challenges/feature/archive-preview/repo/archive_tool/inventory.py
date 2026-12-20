"""Selection policy shared by archive creation and reporting."""
import os
from pathlib import Path


def inventory(root):
    root = Path(root)
    if not root.is_dir():
        raise ValueError('source must be an existing directory')
    files = []
    for current, dirs, names in os.walk(root, followlinks=False):
        directory = Path(current)
        dirs[:] = [d for d in dirs if not (directory / d).is_symlink()]
        for name in names:
            path = directory / name
            if path.is_symlink() or not path.is_file():
                continue
            files.append({'path': path.relative_to(root).as_posix(),
                          'size': path.stat().st_size})
    return sorted(files, key=lambda item: item['path'])
