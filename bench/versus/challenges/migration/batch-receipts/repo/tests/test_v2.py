"""Examples of the per-record policy expected by import clients."""
import json
import unittest
from receipts import Service


def row(key, customer, invoice, subtotal='1.00', rate='0'):
    return {'key': key, 'customer': customer, 'invoice': invoice, 'subtotal': subtotal, 'rate_bps': rate}


class ReceiptsV2(unittest.TestCase):
    def test_partial_batch_credit_and_tax(self):
        service = Service({'harbor': 100, 'orchard': 0})
        result = service.ingest([row('a','harbor','H-1','2.01','2500'), row('b','missing','M-1'), row('c','orchard','O-1','0.05','1000')])
        self.assertEqual(result, [
            {'key':'a','status':'accepted','code':'ok','invoice':'H-1','gross_cents':251,'credit_cents':100,'due_cents':151},
            {'key':'b','status':'rejected','code':'unknown_customer','invoice':'M-1','gross_cents':0,'credit_cents':0,'due_cents':0},
            {'key':'c','status':'accepted','code':'ok','invoice':'O-1','gross_cents':6,'credit_cents':0,'due_cents':6}])
        self.assertEqual(service.report()['gross_cents'], 257)
        self.assertEqual([event['status'] for event in service.events()], ['accepted','rejected','accepted'])
        self.assertTrue(service.reconcile())

    def test_durable_replay_and_conflict(self):
        service = Service({'harbor': 300})
        good = row('one','harbor','H-1')
        bad = row('two','other','H-2')
        first = service.ingest([good, bad])
        saved = service.dump()
        restored = Service.load(saved)
        self.assertEqual(restored.dump(), saved)
        retries = restored.ingest([dict(reversed(list(good.items()))), bad, row('one','harbor','H-3'), row('two','harbor','H-2')])
        self.assertEqual([r['status'] for r in retries], ['duplicate','duplicate','conflict','conflict'])
        self.assertEqual([r['code'] for r in retries], ['ok','unknown_customer','replay_conflict','replay_conflict'])
        self.assertEqual(restored.dump(), saved)
        self.assertEqual(restored.report(), service.report())
        self.assertEqual(len(first), 2)

    def test_duplicate_in_batch_and_diagnostic_priority(self):
        service = Service({'a': 0})
        good = row('k','a','i')
        invalid = row('bad','a','j','1','bad')
        results = service.ingest([good, good, invalid, row('other','a','i'), {}, 7])
        self.assertEqual([r['code'] for r in results], ['ok','ok','invalid_subtotal','invoice_exists','invalid_key','invalid_key'])
        self.assertEqual([r['status'] for r in results], ['accepted','duplicate','rejected','rejected','rejected','rejected'])
        self.assertEqual(len(service.events()), 3)
        self.assertEqual(service.report()['gross_cents'], 100)
