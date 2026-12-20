import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from billing import BillingService, Invoice, Line
from billing.batch import BatchItem
from billing.importer import read_invoices, write_invoices
from billing.ledger import Ledger
from billing.money import format_money, parse_money
from billing.pricing import quote
from billing.reconcile import customer_balances
from billing.render import quote_text, statement_csv
from billing.store import Archive


class LegacyIntegration(unittest.TestCase):
    def test_csv_roundtrip_and_existing_pricing(self):
        text = Path('fixtures/orders.csv').read_text()
        records = read_invoices(text)
        self.assertEqual(len(records), 2)
        self.assertEqual(records[0].lines[0].description, 'Freight, insured')
        self.assertEqual([i.to_dict() for i in read_invoices(write_invoices(records))],
                         [i.to_dict() for i in records])
        result = quote(records[0], [{'id': 'bulk', 'minimum_cents': 2000, 'basis_points': 1000}], 800)
        self.assertEqual((result['gross_cents'], result['discount_cents']), (3000, 300))
        self.assertEqual(result['tax_cents'], 180)
        self.assertEqual(result['total_cents'], 2880)
        self.assertIn('Total: 28.80', quote_text(result))
        self.assertEqual(parse_money(format_money(-1234)), -1234)

    def test_stage_and_archive_reconciliation(self):
        text = Path('fixtures/orders.csv').read_text()
        service = BillingService()
        staged, summary = service.stage_batch([BatchItem('desk', text)])
        self.assertEqual(summary['invoice_count'], 2)
        self.assertEqual(service.archive.invoices(), [])
        service = BillingService(staged)
        service.capture('cap-1', {'id': 'P1', 'invoice_id': 'INV-1', 'amount_cents': 2000, 'date': '2025-01-12'})
        self.assertEqual(service.reconcile()['due_cents'], 5000)
        receipt = service.receipt('INV-1')
        self.assertEqual((receipt['captured_cents'], receipt['due_cents']), (2000, 1000))
        self.assertEqual(receipt['events'][0]['id'], 'P1')
        balances = customer_balances(service.reconcile())
        self.assertEqual([x['customer'] for x in balances], ['harbor', 'ridge'])
        report = service.statement('harbor', '2025-01-01', '2025-02-01')
        self.assertEqual(report['due_cents'], 1000)
        self.assertIn('invoice,INV-1,3000', statement_csv(report))
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'archive.json'
            service.save(path)
            reloaded = BillingService.open(path)
            self.assertEqual(reloaded.statement('harbor', '2025-01-01', '2025-02-01'), report)
            self.assertEqual(reloaded.archive.ledger.invoice_balance('INV-1'), 2000)

    def test_cli_uses_public_import_and_quote(self):
        output = subprocess.check_output([sys.executable, '-m', 'billing', 'import', 'fixtures/orders.csv'], text=True)
        self.assertEqual(len(json.loads(output)), 2)
        output = subprocess.check_output([sys.executable, '-m', 'billing', 'quote', 'fixtures/quote.json'], text=True)
        self.assertEqual(json.loads(output)['total_cents'], 2680)

    def test_ledger_refund_and_invalid_records(self):
        ledger = Ledger()
        payment = {'id': 'P', 'invoice_id': 'I', 'amount_cents': 1000, 'date': '2025-01-01'}
        self.assertEqual(ledger.capture('k1', payment), payment)
        self.assertEqual(ledger.capture('k1', payment), payment)
        ledger.refund('k2', {'id': 'R', 'payment_id': 'P', 'amount_cents': 300, 'date': '2025-01-02'})
        self.assertEqual(ledger.invoice_balance('I'), 700)
        with self.assertRaises(ValueError):
            ledger.refund('k3', {'id': 'R2', 'payment_id': 'P', 'amount_cents': 701, 'date': '2025-01-03'})
        with self.assertRaises(ValueError):
            Line('x', 'bad', 0, 100)
