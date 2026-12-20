"""Stable SDK surface for import clients."""
from . import batch, journal, reconcile, reports, snapshot
from .state import State


class Service:
    def __init__(self, credits):
        self._state = State(credits)

    def ingest(self, rows):
        return batch.import_rows(self._state, rows)

    def dump(self):
        return snapshot.dumps(self._state)

    @classmethod
    def load(cls, text):
        service = cls({})
        service._state = snapshot.loads(text)
        return service

    def report(self):
        return reports.balance(self._state)

    def reconcile(self):
        return reconcile.check(self._state)

    def events(self):
        return journal.read(self._state.events)
