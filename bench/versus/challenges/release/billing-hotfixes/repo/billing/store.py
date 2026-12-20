"""A small JSON archive used by the desktop billing console.

Saving uses a temporary file in the destination directory followed by an
atomic replace.  Loading constructs and validates a fresh archive before it
can be used, instead of exposing partially parsed invoices to the caller.
"""

import json
import os
from pathlib import Path
import tempfile
from .ledger import Ledger
from .models import Invoice


class Archive:
    VERSION = 1

    def __init__(self, invoices=(), ledger=None):
        self._invoices = {}
        for invoice in invoices:
            self.add(invoice)
        self.ledger = ledger if ledger is not None else Ledger()
        if not isinstance(self.ledger, Ledger):
            raise ValueError('expected ledger')

    def add(self, invoice):
        if not isinstance(invoice, Invoice):
            raise ValueError('expected Invoice')
        if invoice.id in self._invoices:
            raise ValueError('duplicate invoice id')
        # Round-trip to avoid retaining caller-owned mutable metadata.
        self._invoices[invoice.id] = Invoice.from_dict(invoice.to_dict())

    def get(self, invoice_id):
        if invoice_id not in self._invoices:
            raise ValueError('unknown invoice')
        return Invoice.from_dict(self._invoices[invoice_id].to_dict())

    def invoices(self, customer=None):
        values = self._invoices.values()
        if customer is not None:
            values = [invoice for invoice in values if invoice.customer == customer]
        return [Invoice.from_dict(invoice.to_dict())
                for invoice in sorted(values, key=lambda item: (item.issued, item.id))]

    def next_id(self):
        suffixes = [key[4:] for key in self._invoices
                    if key.startswith('INV-') and key[4:].isdigit()]
        last = int(max(suffixes)) if suffixes else 0
        return f'INV-{last + 1}'

    def to_dict(self):
        return {'version': self.VERSION,
                'invoices': [invoice.to_dict() for invoice in self.invoices()],
                'ledger': self.ledger.snapshot()}

    @classmethod
    def from_dict(cls, data):
        if not isinstance(data, dict) or data.get('version') != cls.VERSION:
            raise ValueError('unsupported archive version')
        invoices = data.get('invoices')
        if not isinstance(invoices, list):
            raise ValueError('invalid invoice list')
        return cls((Invoice.from_dict(item) for item in invoices),
                   Ledger(data.get('ledger')))

    @classmethod
    def load(cls, filename):
        try:
            with open(filename, encoding='utf-8') as stream:
                data = json.load(stream)
        except (OSError, json.JSONDecodeError) as exc:
            raise ValueError('cannot load archive') from exc
        return cls.from_dict(data)

    def save(self, filename):
        target = Path(filename)
        payload = json.dumps(self.to_dict(), sort_keys=True, indent=2, allow_nan=False) + '\n'
        temporary = None
        try:
            with tempfile.NamedTemporaryFile(mode='w', encoding='utf-8',
                                             dir=target.parent, delete=False) as stream:
                temporary = stream.name
                stream.write(payload)
                stream.flush()
                os.fsync(stream.fileno())
            os.replace(temporary, target)
            temporary = None
        finally:
            if temporary is not None:
                try:
                    os.unlink(temporary)
                except FileNotFoundError:
                    pass
