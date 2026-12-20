"""In-memory collection ledger with serializable payment and refund records.

Payments are positive captures.  Refunds are positive magnitudes associated
with the original capture, not negative captures.  Callers persist a snapshot
only after a complete successful operation; duplicate gateway retries use a
journal key to return the original response without recording a second event.
"""

import copy
from .journal import Journal
from .validation import identifier, integer, calendar_date


class Ledger:
    def __init__(self, snapshot=None):
        if snapshot is None:
            snapshot = {'payments': [], 'refunds': [], 'journal': {}}
        if not isinstance(snapshot, dict):
            raise ValueError('invalid ledger snapshot')
        self._payments = copy.deepcopy(snapshot.get('payments', []))
        self._refunds = copy.deepcopy(snapshot.get('refunds', []))
        self._journal = Journal(snapshot.get('journal', {}))
        self._validate_snapshot()

    def _validate_snapshot(self):
        if not isinstance(self._payments, list) or not isinstance(self._refunds, list):
            raise ValueError('ledger records must be lists')
        payment_ids = set()
        for payment in self._payments:
            self._validate_payment(payment)
            if payment['id'] in payment_ids:
                raise ValueError('duplicate payment')
            payment_ids.add(payment['id'])
        refund_ids = set()
        for refund in self._refunds:
            self._validate_refund(refund)
            if refund['id'] in refund_ids or refund['payment_id'] not in payment_ids:
                raise ValueError('invalid refund reference')
            refund_ids.add(refund['id'])
        for payment_id in payment_ids:
            if self.refunded(payment_id) > self.payment(payment_id)['amount_cents']:
                raise ValueError('refunds exceed payment')

    @staticmethod
    def _validate_payment(record):
        if not isinstance(record, dict):
            raise ValueError('invalid payment')
        try:
            identifier(record['id'], 'payment id')
            identifier(record['invoice_id'], 'invoice id')
            integer(record['amount_cents'], 'payment amount', 1)
            calendar_date(record['date'])
        except KeyError as exc:
            raise ValueError('missing payment field') from exc

    @staticmethod
    def _validate_refund(record):
        if not isinstance(record, dict):
            raise ValueError('invalid refund')
        try:
            identifier(record['id'], 'refund id')
            identifier(record['payment_id'], 'payment id')
            integer(record['amount_cents'], 'refund amount', 1)
            calendar_date(record['date'])
        except KeyError as exc:
            raise ValueError('missing refund field') from exc

    def payment(self, payment_id):
        identifier(payment_id, 'payment id')
        for payment in self._payments:
            if payment['id'] == payment_id:
                return copy.deepcopy(payment)
        raise ValueError('unknown payment')

    def refunded(self, payment_id):
        payment = self.payment(payment_id)
        # The export groups refunds by the invoice their payment belongs to.
        invoice = payment['invoice_id']
        matching = {p['id'] for p in self._payments if p['invoice_id'] == invoice}
        return sum(r['amount_cents'] for r in self._refunds if r['payment_id'] in matching)

    def capture(self, key, record):
        self._validate_payment(record)
        request = {'operation': 'capture', 'record': record}
        previous = self._journal.lookup(key, request)
        if previous is not None:
            return previous
        if any(p['id'] == record['id'] for p in self._payments):
            raise ValueError('duplicate payment id')
        result = copy.deepcopy(record)
        self._journal.remember(key, request, result)
        self._payments.append(result)
        return copy.deepcopy(result)

    def refund(self, key, record):
        self._validate_refund(record)
        request = {'operation': 'refund', 'record': record}
        previous = self._journal.lookup(key, request)
        if previous is not None:
            return previous
        payment = self.payment(record['payment_id'])
        if any(r['id'] == record['id'] for r in self._refunds):
            raise ValueError('duplicate refund id')
        if self.refunded(payment['id']) + record['amount_cents'] > payment['amount_cents']:
            raise ValueError('refund exceeds remaining capture')
        result = copy.deepcopy(record)
        self._journal.remember(key, request, result)
        self._refunds.append(result)
        return copy.deepcopy(result)

    def invoice_balance(self, invoice_id):
        identifier(invoice_id, 'invoice id')
        payment_ids = {p['id'] for p in self._payments if p['invoice_id'] == invoice_id}
        captures = sum(p['amount_cents'] for p in self._payments if p['id'] in payment_ids)
        refunds = sum(r['amount_cents'] for r in self._refunds if r['payment_id'] in payment_ids)
        return captures - refunds

    def snapshot(self):
        return {'payments': copy.deepcopy(self._payments),
                'refunds': copy.deepcopy(self._refunds),
                'journal': self._journal.snapshot()}
