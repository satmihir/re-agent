import json
import subprocess
import sys
import pytest
from catalog import Catalog, read_csv, read_json, read_orders, load_snapshot


def test_legacy_desk(tmp_path):
    rows = read_json('fixtures/products.json')
    assert rows == read_csv('fixtures/products.csv')
    catalog = Catalog(rows + [{**rows[0], 'stock': 10}])
    assert catalog.lookup('pen') == {'id':'pen','name':'Blue pen','price_cents':125,'stock':10}
    catalog.set_promotion('pen', 99)
    assert catalog.price_list() == [{'id':'pen','price_cents':99}, {'id':'pad','price_cents':450}]
    assert catalog.reserve(read_orders('fixtures/orders.json')) == [{'id':'pen','quantity':3}, {'id':'pad','quantity':1}]
    assert catalog.inventory()[0]['stock'] == 7
    assert len(catalog.audit_log()) == 2
    path = tmp_path / 'snapshot.json'
    catalog.save(path)
    restored = load_snapshot(path)
    assert restored.inventory() == catalog.inventory()
    assert restored.price_list() == catalog.price_list()
    assert restored.audit_log() == catalog.audit_log()


def test_reservation_is_atomic():
    catalog = Catalog(read_json('fixtures/products.json'))
    before = catalog.inventory()
    with pytest.raises(ValueError):
        catalog.reserve([{'id':'pen','quantity':1}, {'id':'pad','quantity':100}])
    assert catalog.inventory() == before
    assert catalog.audit_log() == []


def test_cli():
    output = subprocess.check_output([sys.executable, '-m', 'catalog.cli', 'reserve', 'fixtures/products.csv', '--format', 'csv', '--orders', 'fixtures/orders.json'], text=True)
    result = json.loads(output)
    assert result['allocations'] == [{'id':'pen','quantity':3}, {'id':'pad','quantity':1}]
    assert result['inventory'][0]['stock'] == 5


def test_partner_transfer_booking_and_merge(tmp_path):
    c = Catalog(read_json('fixtures/products.json'))
    c.import_partner('fixtures/partners.csv')
    assert c.partner_inventory('market')[0] == {'partner':'market','sku':'blue-pen','id':'pen','stock':8,'price_cents':125}
    c.set_promotion('pen', 99)
    assert c.partner_inventory('market')[0]['price_cents'] == 99
    assert c.transfer('pen', 'pad', 2) == {'action':'transfer','source':'pen','destination':'pad','quantity':2}
    assert c.book('order1', [{'id':'pad','quantity':2}]) == [{'id':'pad','quantity':2}]
    before = c.inventory(), c.audit_log()
    assert c.book('order1', [{'id':'pad','quantity':1},{'id':'pad','quantity':1}]) == [{'id':'pad','quantity':2}]
    with pytest.raises(ValueError): c.book('order1', [{'id':'pad','quantity':3}])
    assert (c.inventory(), c.audit_log()) == before
    snap = tmp_path / 'saved.json'; c.save(snap)
    restored = load_snapshot(snap)
    assert restored.partner_inventory('market') == c.partner_inventory('market')
    restored.book('order1', [{'id':'pad','quantity':2}])
    assert restored.inventory() == c.inventory()
    another = Catalog(read_json('fixtures/products.json'))
    another.merge(snap)
    assert another.inventory() == c.inventory()
    assert another.audit_log() == c.audit_log()


def test_workflow_cli(tmp_path):
    snap = tmp_path / 'state.json'
    def run(*args):
        return json.loads(subprocess.check_output([sys.executable,'-m','catalog.cli',*args], text=True))
    partner = run('partner','fixtures/products.json','--partner-file','fixtures/partners.csv','--partner','market')
    assert partner[0]['id'] == 'pen'
    transfer = run('transfer','fixtures/products.json','--id','pen','--to','pad','--quantity','2','--snapshot-out',str(snap))
    assert transfer['inventory'][0]['stock'] == 6
    booked = run('book','fixtures/products.json','--snapshot-in',str(snap),'--orders','fixtures/orders.json','--order-id','first','--snapshot-out',str(snap))
    assert booked['inventory'][0]['stock'] == 3
    replay = run('book','fixtures/products.json','--snapshot-in',str(snap),'--orders','fixtures/orders.json','--order-id','first')
    assert replay['inventory'] == booked['inventory']
