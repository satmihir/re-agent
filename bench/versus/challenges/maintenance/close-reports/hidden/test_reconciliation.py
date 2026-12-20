import json
import subprocess
import sys


def report(tmp_path, employees, ledger=(), quarter='2026-Q2'):
    path = tmp_path / 'batch.json'
    path.write_text(json.dumps({'employees': employees, 'ledger': ledger, 'quarter': quarter}))
    return json.loads(subprocess.check_output([sys.executable, 'app.py', str(path)], text=True))


def salary(**changes):
    row = {'employee': 's', 'kind': 'salary', 'annual': '52000', 'paid_days': 10,
           'period_days': 10, 'tax': {'previous': '0', 'cap': '100000', 'rate': '0'}}
    row.update(changes)
    return row


def hourly(**changes):
    row = {'employee': 'h', 'kind': 'hourly', 'rate': '20', 'weeks': [2400],
           'tax': {'previous': '0', 'cap': '100000', 'rate': '0'}}
    row.update(changes)
    return row


def test_proration_and_weekly_overtime(tmp_path):
    rows = [salary(paid_days=3, period_days=8), hourly(rate='24', weeks=[2550, 2250])]
    p = report(tmp_path, rows)['payments']
    assert p[0]['base'] == '750.00'
    assert p[1]['base'] == '1950.00'


def test_cap_and_benefit(tmp_path):
    rows = [salary(tax={'previous':'99500','cap':'100000','rate':'0.2'}, benefit='100'),
            hourly(rate='5', weeks=[60], benefit='20', tax={'previous':'100', 'cap':'90', 'rate':'0.3'})]
    p = report(tmp_path, rows)['payments']
    assert (p[0]['benefit'], p[0]['taxable'], p[0]['tax'], p[0]['net']) == ('100.00','1900.00','100.00','1800.00')
    assert (p[1]['benefit'], p[1]['taxable'], p[1]['tax'], p[1]['net']) == ('5.00','0.00','0.00','0.00')


def test_protected_order_and_travel(tmp_path):
    p = report(tmp_path, [hourly(order={'requested':'1000','limit_rate':'0.25','protected':'300'},
                                  travel={'miles':'100','rate':'0.6','advance':'20'}),
                          hourly(weeks=[60], order={'requested':'10','limit_rate':'0.5','protected':'30'},
                                 travel={'miles':'10','rate':'0.5','advance':'12'})])['payments']
    assert (p[0]['garnishment'], p[0]['travel'], p[0]['net']) == ('125.00','40.00','715.00')
    assert (p[1]['garnishment'], p[1]['travel'], p[1]['net']) == ('0.00','0.00','20.00')


def test_stipend_and_half_up(tmp_path):
    p = report(tmp_path, [hourly(rate='0.01', weeks=[30], stipend={'monthly':'90','active_periods':1,'month_periods':3}),
                          hourly(rate='1', weeks=[60], stipend={'monthly':'45','active_periods':2,'month_periods':3})])['payments']
    assert (p[0]['base'], p[0]['stipend'], p[0]['gross']) == ('0.01','30.00','30.01')
    assert (p[1]['stipend'], p[1]['gross']) == ('30.00','31.00')


def test_reversals_and_quarter_filter(tmp_path):
    ledger = [{'employee':'a','quarter':'2026-Q2','amount':'27.22','kind':'posting'},
              {'employee':'a','quarter':'2026-Q2','amount':'7.11','kind':'reversal'},
              {'employee':'a','quarter':'2026-Q1','amount':'100','kind':'posting'},
              {'employee':'b','quarter':'2026-Q2','amount':'10','kind':'posting'},
              {'employee':'b','quarter':'2026-Q2','amount':'10','kind':'reversal'}]
    assert report(tmp_path, [], ledger)['quarter'] == {'a':'20.11','b':'0.00'}
