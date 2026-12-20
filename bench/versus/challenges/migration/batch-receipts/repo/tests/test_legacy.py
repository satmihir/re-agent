"""Accounting outcomes that must survive the importer migration."""
import json
import unittest
from receipts import Service
from receipts.csvio import read as read_csv


class LegacyAccounting(unittest.TestCase):
    def test_credit_tax_and_checkpoint(self):
        service = Service({'harbor': 125, 'orchard': 0})
        rows = read_csv('key,customer,invoice,subtotal,rate_bps\nr1,harbor,H1,2.01,2500\nr2,orchard,O1,0.05,1000\n')
        service.ingest(rows)
        report = service.report()
        self.assertEqual(report['customers'], {'harbor': 0, 'orchard': 0})
        self.assertEqual(report['invoices']['H1'], {'customer': 'harbor', 'gross_cents': 251, 'credit_cents': 125, 'due_cents': 126})
        self.assertEqual(report['invoices']['O1']['gross_cents'], 6)
        self.assertEqual((report['gross_cents'], report['credit_cents'], report['due_cents']), (257, 125, 132))
        self.assertTrue(service.reconcile())
        self.assertEqual(Service.load(service.dump()).report(), report)

    def test_old_checkpoint(self):
        old = json.dumps({'customers': {'harbor': 90}, 'invoices': {'old-7': {'customer': 'harbor', 'gross_cents': 200, 'credit_cents': 100, 'due_cents': 100}}})
        service = Service.load(old)
        self.assertTrue(service.reconcile())
        self.assertEqual(service.report()['gross_cents'], 200)
        report = service.report()
        report['invoices']['old-7']['due_cents'] = -1
        self.assertEqual(service.report()['due_cents'], 100)
