"""In-memory document history with merge and retention operations."""
from copy import deepcopy
from . import events, models, retention, views


class Archive:
    def __init__(self, entries=None):
        self._records = []
        if entries is not None:
            self.merge(entries)

    def append(self, entry):
        item = models.record(entry)
        if item is None:
            self._records.append(item)
            return True
        for existing in self._records:
            if existing['id'] == item['id'] and existing['revision'] == item['revision']:
                if existing == item:
                    return False
                raise ValueError('conflicting revision')
        self._records.append(deepcopy(item))
        return True

    def merge(self, entries):
        if not isinstance(entries, list):
            raise ValueError('expected list of records')
        added = 0
        for item in entries:
            added += self.append(item)
        return added

    def records(self):
        return deepcopy(self._records)

    def snapshot(self):
        return views.snapshot(self._records)

    def get(self, document):
        models.name(document)
        return views.by_id(self._records, document)

    def query(self, start, end, document=None):
        return events.query(self._records, start, end, document)

    def compact(self, keep):
        old = len(self._records)
        self._records = retention.compact(self._records, keep)
        return old - len(self._records)
