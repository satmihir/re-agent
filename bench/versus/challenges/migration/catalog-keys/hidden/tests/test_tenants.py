import csv
import json
import subprocess
import sys
import pytest
from catalog import Catalog, read_csv, read_json, read_orders, load_snapshot


ROWS = [
    {'id':'pen', 'name':'Public pen', 'price_cents':100, 'stock':10},
    {'id':'pen', 'tenant':'acme', 'name':'Acme pen', 'price_cents':300, 'stock':5},
    {'id':'acme/pad', 'name':'Acme pad', 'price_cents':400, 'stock':4},
    {'id':'public/pen', 'tenant':'public', 'name':'Public pen v2', 'price_cents':120, 'stock':9},
    {'id':'pen', 'tenant':'beta', 'name':'Beta pen', 'price_cents':500, 'stock':2},
    {'id':'acme/pen', 'name':'Acme pen v2', 'price_cents':320, 'stock':6},
]


def test_import_reconcile_isolation_and_snapshot(tmp_path):
    path = tmp_path / 'items.json'; path.write_text(json.dumps(ROWS))
    csvpath = tmp_path / 'items.csv'
    with csvpath.open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=['id','tenant','name','price_cents','stock'])
        writer.writeheader(); writer.writerows(ROWS)
    rows = read_json(path)
    assert rows == read_csv(csvpath)
    assert [row['id'] for row in rows] == ['pen','acme/pen','acme/pad','pen','beta/pen','acme/pen']
    catalog = Catalog(rows)
    assert [x['id'] for x in catalog.inventory()] == ['pen','acme/pen','acme/pad','beta/pen']
    assert catalog.lookup('pen')['name'] == 'Public pen v2'
    assert catalog.lookup('public/pen') == catalog.lookup('pen', tenant='public')
    assert catalog.lookup('pen', tenant='acme')['stock'] == 6
    assert catalog.lookup('beta/pen')['price_cents'] == 500
    catalog.set_promotion('pen', 77, tenant='acme')
    assert catalog.lookup('pen', tenant='acme')['price_cents'] == 77
    assert catalog.lookup('pen')['price_cents'] == 120
    assert catalog.lookup('beta/pen')['price_cents'] == 500
    orders = [{'id':'pen','tenant':'acme','quantity':2}, {'id':'public/pen','quantity':1},
              {'id':'acme/pen','quantity':1}, {'id':'beta/pen','quantity':2}]
    opath = tmp_path / 'orders.json'; opath.write_text(json.dumps(orders))
    allocations = catalog.reserve(read_orders(opath))
    assert allocations == [{'id':'acme/pen','quantity':3},{'id':'pen','quantity':1},{'id':'beta/pen','quantity':2}]
    assert [x['stock'] for x in catalog.inventory()] == [8,3,4,0]
    assert [x['id'] for x in catalog.audit_log()] == ['acme/pen','pen','beta/pen']
    assert catalog.price_list() == [{'id':'pen','price_cents':120},{'id':'acme/pen','price_cents':77},{'id':'acme/pad','price_cents':400},{'id':'beta/pen','price_cents':500}]
    snapshot = tmp_path / 'snapshot.json'; catalog.save(snapshot)
    restored = load_snapshot(snapshot)
    assert restored.inventory() == catalog.inventory()
    assert restored.price_list() == catalog.price_list()
    assert restored.audit_log() == catalog.audit_log()
    restored.reserve([{'id':'pen','tenant':'acme','quantity':1}])
    assert restored.lookup('acme/pen')['stock'] == 2
    assert restored.lookup('pen')['stock'] == 8


def test_direct_order_validation_and_no_partial_debit():
    c = Catalog(ROWS)
    before = c.inventory()
    for bad in [[{'id':'pen','quantity':1},{'id':'pen','tenant':'beta','quantity':3}],
                [{'id':'pen','quantity':1},{'id':'acme/pen','tenant':'beta','quantity':1}],
                [{'id':'pen','quantity':1},{'id':'acme/missing','quantity':1}]]:
        with pytest.raises((KeyError,ValueError)):
            c.reserve(bad)
        assert c.inventory() == before
        assert c.audit_log() == []
    with pytest.raises(KeyError): c.lookup('pad', tenant='beta')
    with pytest.raises(ValueError): c.set_promotion('acme/pen', 1, tenant='beta')


@pytest.mark.parametrize('ident,tenant', [('',None),('a/b/c',None),('/a',None),('a/',None),('a b',None),('pen','a/b'),('pen',9),('a/pen','b')])
def test_invalid_keys(ident, tenant):
    with pytest.raises(ValueError):
        Catalog([{'id':ident,'tenant':tenant,'name':'x','price_cents':1,'stock':1}])


def test_cli_roundtrip_and_errors(tmp_path):
    products = tmp_path / 'catalog.json'; products.write_text(json.dumps(ROWS))
    orders = tmp_path / 'orders.json'; orders.write_text(json.dumps([{'id':'pen','tenant':'beta','quantity':1}]))
    def run(*args):
        return subprocess.run([sys.executable,'-m','catalog.cli',*args], capture_output=True, text=True)
    result = run('lookup', str(products), '--id', 'pen', '--tenant', 'beta')
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout)['id'] == 'beta/pen'
    result = run('reserve', str(products), '--orders', str(orders))
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout)['audit'] == [{'action':'reserve','id':'beta/pen','quantity':1}]
    result = run('lookup', str(products), '--id','acme/pen', '--tenant','beta')
    assert result.returncode != 0 and not result.stdout.strip()
