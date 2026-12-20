"""Local checkpoint store: write temp, then atomically replace the target."""
import json
import os
from pathlib import Path
import tempfile
from .archive import Archive
from .versions import filename, list_versions, next_version


class FileStore:
    def __init__(self, directory):
        self.directory = Path(directory)
        self.directory.mkdir(parents=True, exist_ok=True)

    def versions(self):
        return list_versions([item.name for item in self.directory.iterdir() if item.is_file()])

    def save(self, archive):
        version = next_version([item.name for item in self.directory.iterdir() if item.is_file()])
        target = self.directory / filename(version)
        data = {'version': 1, 'records': archive.records()}
        text = json.dumps(data, ensure_ascii=False, sort_keys=True, separators=(',', ':'), allow_nan=False)
        descriptor, temporary = tempfile.mkstemp(prefix='.checkpoint-', dir=self.directory)
        try:
            with os.fdopen(descriptor, 'w', encoding='utf-8') as stream:
                stream.write(text)
                stream.flush()
                os.fsync(stream.fileno())
            os.replace(temporary, target)
        finally:
            if os.path.exists(temporary):
                os.unlink(temporary)
        return version

    def load(self, version=None):
        available = self.versions()
        if version is None:
            if not available:
                raise FileNotFoundError('no checkpoints')
            version = available[-1]
        path = self.directory / filename(version)
        data = json.loads(path.read_text(encoding='utf-8'))
        if not isinstance(data, dict) or data.get('version') != 1 or not isinstance(data.get('records'), list):
            raise ValueError('invalid checkpoint')
        return Archive(data['records'])
