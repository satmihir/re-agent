import copy
import csv
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from receipts import Service


def row(key, customer='a', invoice='invoice', subtotal='1.00', rate='0'):
    return {'key': key, 'customer': customer, 'invoice': invoice, 'subtotal': subtotal, 'rate_bps': rate}


class BatchPolicy(unittest.TestCase):
    def test_rounding_limits_and_financial_invariants(self):
        svc = Service({'a': 51, 'b': 10})
        rows = [row('k1','a','i1','0.05','1000'), row('k2','a','i2','0.45','0'), row('k3','a','i3','0.01','5000'), row('k4','b','i4','0.00','10000')]
        actual = svc.ingest(rows)
        self.assertEqual([(x['gross_cents'], x['credit_cents'], x['due_cents']) for x in actual], [(6,6,0),(45,45,0),(2,0,2),(0,0,0)])
        self.assertEqual(svc.report()['customers'], {'a':0,'b':10})
        self.assertTrue(svc.reconcile())
        self.assertEqual((svc.report()['gross_cents'],svc.report()['credit_cents'],svc.report()['due_cents']), (53,51,2))

    def test_first_rejection_reserves_key_even_after_customer_would_work(self):
        svc = Service({'a':500})
        bad = row('bad','unknown','shared')
        successful = row('good','a','shared','3.00','0')
        outcomes = svc.ingest([bad, successful, bad, row('bad','a','different'), row('other','a','shared')])
        self.assertEqual([r['status'] for r in outcomes], ['rejected','accepted','duplicate','conflict','rejected'])
        self.assertEqual([r['code'] for r in outcomes], ['unknown_customer','ok','unknown_customer','replay_conflict','invoice_exists'])
        self.assertEqual(svc.report()['customers']['a'], 200)
        self.assertEqual([e['key'] for e in svc.events()], ['bad','good','other'])
        before = svc.dump()
        clone = Service.load(before)
        self.assertEqual(clone.ingest([bad])[0]['status'], 'duplicate')
        self.assertEqual(clone.dump(), before)
        outcomes[1]['gross_cents'] = 9999
        events = clone.events(); events.clear()
        report = clone.report(); report['invoices']['shared']['due_cents'] = 999
        self.assertEqual(clone.dump(), before)

    def test_data_validation_and_key_priority(self):
        svc = Service({'a':0})
        cases = [({},'invalid_key'), ({'key':' k ','customer':'a'},'invalid_key'),
                 ({'key':'k','customer':'a'},'invalid_fields'),
                 (row('s','a','s','+1.00','0'),'invalid_subtotal'),
                 (row('t','a','t','1.000','0'),'invalid_subtotal'),
                 (row('u','a','u','1.00','00'),'invalid_rate'),
                 (row('v','a','v','1.00','10001'),'invalid_rate'),
                 (row('w',' a','w'),'invalid_fields'),
                 (row('x','a','x',1.0,'0'),'invalid_subtotal')]
        got = svc.ingest([x for x, _ in cases])
        self.assertEqual([x['code'] for x in got], [code for _,code in cases])
        self.assertEqual(svc.report()['invoices'], {})
        self.assertEqual(len(svc.events()), 7)
        self.assertEqual(svc.ingest([cases[2][0]])[0]['status'], 'duplicate')
        self.assertEqual(svc.ingest([row('k','a','new')])[0]['status'], 'conflict')

    def test_legacy_load_and_validation_of_existing_invoice(self):
        legacy = {'customers': {'a': 100}, 'invoices': {'old': {'customer':'a','gross_cents':10,'credit_cents':4,'due_cents':6}}}
        svc = Service.load(json.dumps(legacy))
        self.assertEqual(svc.events(), [])
        result = svc.ingest([row('old-key','a','old'), row('new','a','new')])
        self.assertEqual([r['code'] for r in result], ['invoice_exists','ok'])
        self.assertEqual(svc.report()['customers']['a'], 0)
        self.assertTrue(svc.reconcile())
        restored = Service.load(svc.dump())
        self.assertEqual(restored.dump(), svc.dump())
        self.assertEqual(restored.ingest([row('new','a','new')])[0]['status'], 'duplicate')

    def test_file_failures_and_reordered_csv(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            state, source, output = [root / x for x in ('s.json','in.csv','out.csv')]
            state.write_text(json.dumps({'customers': {'a': 150}, 'invoices': {}}))
            source.write_text('invoice,subtotal,key,rate_bps,customer\ni1,1.00,k1,0,a\ni2,1.00,k2,0, a\n')
            cmd = [sys.executable,'-m','receipts','import','--state',str(state),'--input',str(source),'--input-format','csv','--output',str(output),'--output-format','csv']
            subprocess.run(cmd, check=True, capture_output=True, text=True)
            records = list(csv.DictReader(io.StringIO(output.read_text())))
            self.assertEqual([r['code'] for r in records], ['ok','invalid_fields'])
            self.assertEqual(records[0]['credit_cents'], '100')
            saved = state.read_text()
            source.write_text('key,customer,invoice,subtotal,rate_bps\nk3,a,i3,1.00\n')
            process = subprocess.run(cmd, capture_output=True, text=True)
            self.assertNotEqual(process.returncode, 0)
            self.assertEqual(state.read_text(), saved)
            source.write_text('{not json')
            cmd[cmd.index('--input-format') + 1] = 'json'
            process = subprocess.run(cmd, capture_output=True, text=True)
            self.assertNotEqual(process.returncode, 0)
            self.assertEqual(state.read_text(), saved)
