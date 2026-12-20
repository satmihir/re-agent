import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from billing import BillingService, Invoice, Line
from billing.allocation import allocate
from billing.batch import BatchItem
from billing.discounts import discount_for
from billing.importer import read_invoices, write_invoices
from billing.ledger import Ledger
from billing.money import round_ratio
from billing.pricing import credit_tax, quote
from billing.proration import Period, prorate, remaining_credit
from billing.retries import RetryQueue
from billing.statements import statement
from billing.store import Archive


def invoice(name, amount=100, adjustment=0, customer='harbor', issued='2025-01-10'):
    return Invoice(name, customer, issued, (Line('L', 'service', 1, amount, True),), adjustment)


def capture(payment_id, amount=100, invoice_id='I'):
    return {'id': payment_id, 'invoice_id': invoice_id,
            'amount_cents': amount, 'date': '2025-01-11'}


def refund(refund_id, payment_id, amount):
    return {'id': refund_id, 'payment_id': payment_id,
            'amount_cents': amount, 'date': '2025-01-12'}


class BillingRepairs(unittest.TestCase):
    def test_bom_import_roundtrip_and_atomicity(self):
        original = Path('fixtures/orders.csv').read_text(encoding='utf-8')
        expected = [item.to_dict() for item in read_invoices(original)]
        self.assertEqual([item.to_dict() for item in read_invoices('\ufeff' + original)], expected)
        self.assertEqual([item.to_dict() for item in read_invoices(write_invoices(read_invoices('\ufeff' + original)))], expected)
        service = BillingService()
        bad = '\ufeff' + original.replace('12.50', 'not-money')
        with self.assertRaises(ValueError):
            service.import_csv(bad)
        self.assertEqual(service.archive.invoices(), [])

    def test_threshold_boundaries(self):
        tiers = [{'id':'two', 'minimum_cents':2000, 'basis_points':2000},
                 {'id':'one', 'minimum_cents':1000, 'basis_points':1000}]
        self.assertEqual(discount_for(999, tiers), {'tier': None, 'cents': 0})
        self.assertEqual(discount_for(1000, tiers), {'tier': 'one', 'cents': 100})
        self.assertEqual(discount_for(2000, tiers), {'tier': 'two', 'cents': 400})
        self.assertEqual(discount_for(2500, tiers), {'tier': 'two', 'cents': 500})

    def test_allocation_largest_remainder_tie_and_zero(self):
        self.assertEqual(allocate(1, {'A': 1, 'B': 2}), {'A': 0, 'B': 1})
        self.assertEqual(allocate(2, {'C': 1, 'B': 1, 'A': 1}), {'A': 1, 'B': 1, 'C': 0})
        self.assertEqual(allocate(0, {'A': 0, 'B': 0}), {'A': 0, 'B': 0})
        self.assertEqual(sum(allocate(93, {'a': 120, 'b': 300, 'c': 110}).values()), 93)
        with self.assertRaises(ValueError):
            allocate(3, {'A': 2})
        record = Invoice('I', 'harbor', '2025-01-01',
                         (Line('A','taxable',1,101,True), Line('B','exempt',1,199,False)))
        result = quote(record, [{'id':'d', 'minimum_cents':0, 'basis_points':100}], 10000)
        self.assertEqual([item['discount_cents'] for item in result['lines']], [1, 2])
        self.assertEqual(result['tax_cents'], 100)

    def test_round_signed_tax_credit(self):
        for numerator, denominator, expected in [(1,2,1), (-1,2,-1), (3,2,2), (-3,2,-2),
                                                  (1,3,0), (-1,3,0), (2,3,1), (-2,3,-1)]:
            with self.subTest(numerator=numerator, denominator=denominator):
                self.assertEqual(round_ratio(numerator, denominator), expected)
        self.assertEqual(credit_tax(-5, 1000), -1)
        self.assertEqual(credit_tax(-15, 1000), -2)

    def test_proration_half_open_leap_and_negative(self):
        period = Period('2024-02-01', '2024-03-01')
        self.assertEqual(prorate(2900, period, Period('2024-02-10', '2024-02-11')), 100)
        self.assertEqual(prorate(-2900, period, Period('2024-02-10', '2024-02-11')), -100)
        self.assertEqual(prorate(2900, period, period), 2900)
        self.assertEqual(prorate(2900, period, Period('2024-03-01', '2024-03-05')), 0)
        self.assertEqual(remaining_credit(2900, period, '2024-02-28'), 200)

    def test_adjustment_credit_is_not_clipped(self):
        result = quote(invoice('I', 100, -250))
        self.assertEqual(result['total_cents'], -150)
        self.assertEqual(result['adjustment_cents'], -250)
        service = BillingService(Archive([invoice('I', 100, -250)]))
        self.assertEqual(service.statement('harbor', '2025-01-01', '2025-02-01')['due_cents'], -150)
        self.assertEqual(service.reconcile()['invoices'][0]['status'], 'credit')
        self.assertEqual(service.receipt('I')['due_cents'], -150)

    def test_refunds_are_scoped_to_each_capture_and_survive_reload(self):
        ledger = Ledger()
        ledger.capture('pay1', capture('P1', 100))
        ledger.capture('pay2', capture('P2', 80))
        ledger.refund('ref1', refund('R1', 'P1', 90))
        ledger.refund('ref2', refund('R2', 'P2', 80))
        self.assertEqual(ledger.refunded('P1'), 90)
        self.assertEqual(ledger.refunded('P2'), 80)
        self.assertEqual(ledger.invoice_balance('I'), 10)
        restored = Ledger(ledger.snapshot())
        self.assertEqual(restored.refunded('P2'), 80)
        before = restored.snapshot()
        with self.assertRaises(ValueError):
            restored.refund('bad', refund('R3', 'P1', 11))
        self.assertEqual(restored.snapshot(), before)

    def test_idempotency_conflict_after_replay_and_restore(self):
        ledger = Ledger()
        first = capture('P1', 100)
        self.assertEqual(ledger.capture('key', first), first)
        self.assertEqual(ledger.capture('key', dict(first)), first)
        ledger = Ledger(ledger.snapshot())
        before = ledger.snapshot()
        with self.assertRaises(ValueError):
            ledger.capture('key', capture('P2', 100))
        self.assertEqual(ledger.snapshot(), before)
        with self.assertRaises(ValueError):
            ledger.refund('key', refund('R1', 'P1', 1))
        self.assertEqual(ledger.snapshot(), before)
        self.assertEqual(ledger.capture('key', first), first)

    def test_due_at_now_and_backoff(self):
        queue = RetryQueue(base_seconds=10, max_seconds=20)
        queue.add('later', '2025-01-01T12:00:01')
        queue.add('at', '2025-01-01T12:00:00')
        queue.add('before', '2025-01-01T11:59:59')
        self.assertEqual([x['id'] for x in queue.due('2025-01-01T12:00:00')], ['before', 'at'])
        self.assertEqual(queue.fail('at', '2025-01-01T12:00:00')['next_at'], '2025-01-01T12:00:10')
        self.assertEqual(queue.fail('at', '2025-01-01T12:00:10')['next_at'], '2025-01-01T12:00:30')
        self.assertEqual(queue.fail('at', '2025-01-01T12:00:30')['next_at'], '2025-01-01T12:00:50')

    def test_statement_half_open_for_every_event_kind(self):
        def events(prefix):
            return [{'id':prefix + '1', 'customer':'harbor', 'date':'2025-01-01', 'amount_cents':100},
                    {'id':prefix + '2', 'customer':'harbor', 'date':'2025-01-31', 'amount_cents':10},
                    {'id':prefix + '3', 'customer':'harbor', 'date':'2025-02-01', 'amount_cents':999},
                    {'id':prefix + '4', 'customer':'ridge', 'date':'2025-01-10', 'amount_cents':500}]
        report = statement('harbor', '2025-01-01', '2025-02-01', events('i'), events('p'), events('r'))
        self.assertEqual([x['id'] for x in report['invoices']], ['i1','i2'])
        self.assertEqual([x['id'] for x in report['payments']], ['p1','p2'])
        self.assertEqual([x['id'] for x in report['refunds']], ['r1','r2'])
        self.assertEqual(report['due_cents'], 110)

    def test_numeric_sequence_and_archive_persistence(self):
        archive = Archive([invoice('INV-9'), invoice('INV-10'), invoice('custom')])
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'archive.json'
            archive.save(path)
            restored = Archive.load(path)
            self.assertEqual(restored.next_id(), 'INV-11')
            self.assertEqual(json.loads(subprocess.check_output([sys.executable, '-m', 'billing', 'next-id', str(path)], text=True)), 'INV-11')
            restored.add(invoice(restored.next_id()))
            restored.save(path)
            self.assertEqual(Archive.load(path).next_id(), 'INV-12')

    def test_sdk_batch_and_cli_share_repaired_behavior(self):
        fixture = Path('fixtures/orders.csv').read_text(encoding='utf-8')
        service = BillingService(tiers=[{'id':'boundary', 'minimum_cents':3000, 'basis_points':1000}])
        staged, summary = service.stage_batch([BatchItem('partner', '\ufeff' + fixture)])
        self.assertEqual(summary['invoice_count'], 2)
        self.assertEqual(service.archive.invoices(), [])
        self.assertEqual(BillingService(staged, service.tiers).quote(staged.get('INV-1'))['discount_cents'], 300)
        with tempfile.TemporaryDirectory() as temp:
            source = Path(temp) / 'orders.csv'
            source.write_text('\ufeff' + fixture, encoding='utf-8')
            parsed = json.loads(subprocess.check_output([sys.executable, '-m', 'billing', 'import', str(source)], text=True))
            self.assertEqual(parsed[0]['id'], 'INV-1')
            self.assertEqual(parsed[0]['lines'][0]['description'], 'Freight, insured')
