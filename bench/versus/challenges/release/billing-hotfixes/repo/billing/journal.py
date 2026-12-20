"""Idempotency keys for operations sent by a flaky collection gateway.

The journal stores the completed operation's input and response.  It does not
perform network calls; a caller can persist the snapshot with the ledger and
replay it after a process restart.
"""

import copy
import json
from .validation import identifier


class Journal:
    def __init__(self, records=None):
        self._records = {}
        if records is not None:
            if not isinstance(records, dict):
                raise ValueError('journal snapshot must be a mapping')
            for key, record in records.items():
                identifier(key, 'idempotency key')
                if not isinstance(record, dict) or set(record) != {'request', 'response'}:
                    raise ValueError('invalid journal record')
                self._records[key] = copy.deepcopy(record)

    def lookup(self, key, request):
        identifier(key, 'idempotency key')
        self._check_json(request)
        record = self._records.get(key)
        if record is None:
            return None
        return copy.deepcopy(record['response'])

    def remember(self, key, request, response):
        identifier(key, 'idempotency key')
        self._check_json(request)
        self._check_json(response)
        if key in self._records:
            raise ValueError('idempotency key already recorded')
        self._records[key] = {'request': copy.deepcopy(request),
                              'response': copy.deepcopy(response)}

    def snapshot(self):
        return copy.deepcopy(self._records)

    @staticmethod
    def _check_json(value):
        try:
            json.dumps(value, allow_nan=False, sort_keys=True)
        except (ValueError, TypeError) as exc:
            raise ValueError('journal data must be JSON') from exc

    def __len__(self):
        return len(self._records)
