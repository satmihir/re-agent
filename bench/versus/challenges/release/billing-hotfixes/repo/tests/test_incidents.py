"""A few customer examples received by support; see the release request."""

import unittest
from pathlib import Path
from billing import BillingService, Invoice, Line
from billing.allocation import allocate
from billing.money import percent
from billing.pricing import quote
from billing.proration import Period, prorate
from billing.retries import RetryQueue


class CustomerExamples(unittest.TestCase):
    def test_partner_bom_export(self):
        data = '\ufeff' + Path('fixtures/orders.csv').read_text()
        invoices = BillingService().import_csv(data)
        self.assertEqual(invoices[0]['lines'][0]['description'], 'Freight, insured')

    def test_exact_discount_and_weighted_credit(self):
        invoice = Invoice('I', 'harbor', '2025-01-01', (Line('x', 'work', 1, 1000),))
        result = quote(invoice, [{'id':'gold', 'minimum_cents':1000, 'basis_points':1000}])
        self.assertEqual(result['discount_cents'], 100)
        self.assertEqual(allocate(1, {'A': 1, 'B': 2}), {'A': 0, 'B': 1})

    def test_negative_tax_rounding_and_calendar_day(self):
        self.assertEqual(percent(-5, 1000), -1)
        self.assertEqual(prorate(3000, Period('2025-01-01','2025-01-31'),
                                 Period('2025-01-05','2025-01-06')), 100)

    def test_collection_job_at_boundary(self):
        queue = RetryQueue()
        queue.add('p1', '2025-01-10T12:00:00')
        self.assertEqual([job['id'] for job in queue.due('2025-01-10T12:00:00')], ['p1'])
