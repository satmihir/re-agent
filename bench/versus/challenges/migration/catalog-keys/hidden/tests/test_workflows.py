import csv
import json
import subprocess
import sys
import pytest
from catalog import Catalog, load_snapshot


ROWS = [{'id':'pen','name':'Public','stock':9,'price_cents':100},
        {'id':'pen','tenant':'acme','name':'Acme','stock':6,'price_cents':200},
        {'id':'pad','tenant':'acme','name':'Pad','stock':4,'price_cents':500},
        {'id':'pen','tenant':'beta','name':'Beta','stock':5,'price_cents':300}]


def test_partner_scoping_and_atomic_import(tmp_path):
    c = Catalog(ROWS); c.set_promotion('pen', 175, tenant='acme')
    path = tmp_path / 'p.csv'
    path.write_text('partner,sku,id,tenant\nmarket,one,pen,acme\nmarket,two,pen,beta\nother,one,pen,\n')
    c.import_partner(path)
    assert c.partner_inventory('market') == [
        {'partner':'market','sku':'one','id':'acme/pen','stock':6,'price_cents':175},
        {'partner':'market','sku':'two','id':'beta/pen','stock':5,'price_cents':300}]
    assert c.partner_inventory('other')[0]['id'] == 'pen'
    path.write_text('partner,sku,id,tenant\nmarket,one,pen,beta\nmarket,bad,missing,acme\n')
    with pytest.raises(KeyError): c.import_partner(path)
    assert c.partner_inventory('market')[0]['id'] == 'acme/pen'


def test_transfer_and_booking_isolation(tmp_path):
    c = Catalog(ROWS); c.set_promotion('pen', 175, tenant='acme')
    assert c.transfer('pen','pen',2,source_tenant='acme',destination_tenant='beta') == {'action':'transfer','source':'acme/pen','destination':'beta/pen','quantity':2}
    assert c.lookup('pen',tenant='acme')['stock'] == 4
    assert c.lookup('pen',tenant='beta')['stock'] == 7
    assert c.lookup('pen',tenant='acme')['price_cents'] == 175
    assert c.lookup('pen',tenant='beta')['price_cents'] == 300
    before = c.inventory(), c.audit_log()
    for source,dest,qty in [('acme/pen','acme/pen',1),('beta/pen','acme/pen',100),('acme/pen','missing',1)]:
        with pytest.raises((ValueError,KeyError)): c.transfer(source,dest,qty)
        assert (c.inventory(),c.audit_log()) == before
    lines = [{'id':'pen','quantity':2},{'id':'pad','quantity':1},{'id':'acme/pen','quantity':1}]
    assert c.book('order1', lines, tenant='acme') == [{'id':'acme/pen','quantity':3},{'id':'acme/pad','quantity':1}]
    c.book('order1',[{'id':'pen','quantity':1}],tenant='beta')
    state = c.inventory(), c.audit_log()
    assert c.book('acme/order1',[{'id':'pad','quantity':1},{'id':'pen','quantity':3}]) == [{'id':'acme/pen','quantity':3},{'id':'acme/pad','quantity':1}]
    for bad in [[{'id':'pen','quantity':2}], [{'id':'beta/pen','quantity':1}], []]:
        with pytest.raises(ValueError): c.book('order1',bad,tenant='acme')
        assert (c.inventory(),c.audit_log()) == state
    path = tmp_path / 's.json'; c.save(path); r = load_snapshot(path)
    assert json.loads(path.read_text())['version'] == 2
    assert r.inventory() == c.inventory() and r.audit_log() == c.audit_log()
    r.book('order1',lines,tenant='acme')
    assert r.inventory() == c.inventory() and r.audit_log() == c.audit_log()


def test_snapshot_aliases_merge_and_conflicts(tmp_path):
    c = Catalog(ROWS)
    data = {'version':2,'items':[{'id':'public/pen','name':'New public','stock':4,'price_cents':150}, {'id':'acme/pen','name':'New acme','stock':3,'price_cents':220}],
            'promotions':{'public/pen':130,'acme/pen':180},
            'audit':[{'action':'reserve','id':'public/pen','quantity':1},{'action':'transfer','source':'public/pen','destination':'acme/pen','quantity':2}],
            'partners':[{'partner':'market','sku':'x','id':'acme/pen'}],
            'bookings':{'public/order2':[{'id':'public/pen','quantity':1}], 'acme/order2':[{'id':'acme/pen','quantity':1}]}}
    p = tmp_path / 's.json'; p.write_text(json.dumps(data))
    c.merge(p)
    assert c.lookup('pen')['name'] == 'New public' and c.lookup('pen')['price_cents'] == 130
    assert c.audit_log()[0]['id'] == 'pen' and c.audit_log()[1]['source'] == 'pen'
    assert c.partner_inventory('market')[0]['id'] == 'acme/pen'
    before = c.inventory(), c.audit_log(), c.price_list(), c.partner_inventory('market')
    c.book('order2',[{'id':'pen','quantity':1}],tenant='acme')
    assert (c.inventory(), c.audit_log(), c.price_list(), c.partner_inventory('market')) == before
    data['bookings']['acme/order2'][0]['quantity'] = 2
    data['items'][0]['stock'] = 1
    p.write_text(json.dumps(data))
    with pytest.raises(ValueError): c.merge(p)
    assert (c.inventory(), c.audit_log(), c.price_list(), c.partner_inventory('market')) == before
    old = tmp_path / 'old.json'; old.write_text(json.dumps({'items':[{'id':'pen','name':'Old','price_cents':9,'stock':2}],'promotions':{'pen':3},'audit':[]}))
    assert load_snapshot(old).lookup('pen')['price_cents'] == 3


def test_cli_scoped_booking_replay_and_partner(tmp_path):
    products = tmp_path / 'items.json'; products.write_text(json.dumps(ROWS))
    orders = tmp_path / 'orders.json'; orders.write_text(json.dumps([{'id':'pen','quantity':2}]))
    state = tmp_path / 'state.json'
    partner = tmp_path / 'p.csv'; partner.write_text('partner,sku,id,tenant\nmarket,x,pen,acme\n')
    def run(*args):
        return subprocess.run([sys.executable,'-m','catalog.cli',*map(str,args)],text=True,capture_output=True)
    out = run('partner',products,'--partner-file',partner,'--partner','market')
    assert out.returncode == 0, out.stderr
    assert json.loads(out.stdout)[0]['id'] == 'acme/pen'
    out = run('transfer',products,'--id','pen','--tenant','acme','--to','pen','--to-tenant','beta','--quantity','1','--snapshot-out',state)
    assert out.returncode == 0, out.stderr
    out = run('book',products,'--snapshot-in',state,'--snapshot-out',state,'--order-id','o','--tenant','acme','--orders',orders)
    assert out.returncode == 0, out.stderr
    booked = json.loads(out.stdout)
    out = run('book',products,'--snapshot-in',state,'--order-id','o','--tenant','acme','--orders',orders)
    assert out.returncode == 0, out.stderr
    assert json.loads(out.stdout)['inventory'] == booked['inventory']
