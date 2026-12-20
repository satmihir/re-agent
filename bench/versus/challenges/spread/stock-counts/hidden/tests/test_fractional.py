from decimal import Decimal as D
import json
import subprocess
import sys

import pytest
from stock import Inventory, snapshot
from stock.receiving import receive
from stock.returns import accept_return
from stock.reservations import reserve, release
from stock.allocation import allocate, ship_reserved
from stock.availability import available
from stock.fulfilment import fulfil
from stock.transfer import transfer
from stock.split import split
from stock.stocktake import stocktake
from stock.adjustments import adjust
from stock.packing import pack
from stock.reorder import shortfall
from stock.costing import value_cents
from stock.report import rows
from stock.movements import apply_csv, write_csv


def test_fractional_workflow_and_reservation_boundaries():
    s = Inventory()
    assert isinstance(s.get('a', 'x'), D)
    assert receive(s, 'a', 'x', '3.125') == D('3.125')
    assert reserve(s, 'a', 'x', D('1.200')) == D('1.2')
    assert allocate(s, 'a', 'x', '0.625') == D('0.625')
    assert available(s, 'a', 'x') == D('1.3')
    before = snapshot.dump(s)
    with pytest.raises(ValueError):
        transfer(s, 'a', 'b', 'x', '1.301')
    assert snapshot.dump(s) == before
    assert transfer(s, 'a', 'b', 'x', '1.250') == D('1.25')
    assert ship_reserved(s, 'a', 'x', '0.7') == D('0.7')
    assert release(s, 'a', 'x', '0.2') == D('0.3')
    assert accept_return(s, 'b', 'x', '0.005') == D('1.255')
    assert adjust(s, 'b', 'x', '-0.155') == D('1.1')
    assert value_cents(s, 'b', 'x', 13) == D('14.3')
    assert isinstance(value_cents(s, 'b', 'x', 13), D)
    assert rows(s) == [{'warehouse': 'a', 'sku': 'x', 'on_hand': D('0.55'), 'reserved': D('0.3'), 'available': D('0.25')},
                       {'warehouse': 'b', 'sku': 'x', 'on_hand': D('1.1'), 'reserved': D(0), 'available': D('1.1')}]


def test_split_fulfil_stocktake_and_packing():
    s = Inventory()
    receive(s, 'hub', 'oil', '5.005')
    reserve(s, 'hub', 'oil', '0.5')
    before = snapshot.dump(s)
    with pytest.raises(ValueError):
        split(s, 'hub', 'oil', [('east', '2.5'), ('west', '2.01')])
    assert snapshot.dump(s) == before
    assert split(s, 'hub', 'oil', [('east', '2.5'), ('west', '1.005')]) == D('3.505')
    assert fulfil(s, 'hub', 'oil', '2.25') == {'reserved': D('1'), 'backorder': D('1.25')}
    assert shortfall(s, 'hub', 'oil', '0.125') == D('0.125')
    assert isinstance(shortfall(s, 'hub', 'oil', 0), D)
    with pytest.raises(ValueError):
        stocktake(s, 'hub', 'oil', '1.499')
    assert stocktake(s, 'hub', 'oil', '1.5') == D(0)
    assert pack({'a': '0.125', 'b': 2}, {'b': D('2.000'), 'a': D('0.125')}) == D('2.125')
    assert isinstance(pack({}, {}), D)
    with pytest.raises(ValueError):
        pack({'a': '0.125'}, {'a': '0.126'})


@pytest.mark.parametrize('bad', [True, 0.1, '1e0', D('NaN'), D('Infinity'), ' 1', '1.0000', '1.', '.5', '1.2.3', None])
def test_invalid_quantities_are_rejected_without_mutating(bad):
    s = Inventory()
    receive(s, 'a', 'x', 3)
    before = snapshot.dump(s)
    with pytest.raises(ValueError):
        receive(s, 'a', 'x', bad)
    assert snapshot.dump(s) == before


def test_zero_and_signed_rules():
    s = Inventory()
    for operation in (receive, reserve, release, allocate, ship_reserved):
        with pytest.raises(ValueError):
            operation(s, 'a', 'x', '0.000')
    with pytest.raises(ValueError):
        adjust(s, 'a', 'x', '0')
    with pytest.raises(ValueError):
        adjust(s, 'a', 'x', '-0.001')
    assert stocktake(s, 'a', 'x', '0.000') == D(0)
    assert shortfall(s, 'a', 'x', '0') == D(0)
    with pytest.raises(ValueError):
        stocktake(s, 'a', 'x', '-0.001')


def test_legacy_snapshot_csv_and_canonical_wire():
    old = {'version': 1, 'stock': [{'warehouse': 'a', 'sku': 'x', 'on_hand': 4, 'reserved': 1}]}
    s = snapshot.load(old)
    csv_text = ('action,warehouse,sku,quantity,destination\n'
                'receive,a,x,0.125,\ntransfer,a,x,1.250,b\nadjust,b,x,-0.050,\n')
    assert apply_csv(s, csv_text) == 3
    assert snapshot.dump(s) == {'version': 1, 'stock': [
        {'warehouse': 'a', 'sku': 'x', 'on_hand': '2.875', 'reserved': '1'},
        {'warehouse': 'b', 'sku': 'x', 'on_hand': '1.2', 'reserved': '0'}]}
    restored = snapshot.loads(snapshot.dumps(s))
    assert restored.get('b', 'x') == D('1.2')
    written = write_csv([{'action': 'adjust', 'warehouse': 'a', 'sku': 'x', 'quantity': D('-0.250'), 'destination': ''},
                         {'action': 'receive', 'warehouse': 'b', 'sku': 'x', 'quantity': '2.000', 'destination': ''}])
    assert '-0.25,' in written and ',2,' in written
    assert apply_csv(s, written) == 2
    assert s.get('a', 'x') == D('2.625')
    before = snapshot.dump(s)
    with pytest.raises(ValueError):
        apply_csv(s, 'action,warehouse,sku,quantity,destination\nreceive,a,x,1.1,\ntransfer,a,x,100,b\n')
    assert snapshot.dump(s) == before


def test_cli_decimal_results_and_report():
    doc = {'version': 1, 'stock': [{'warehouse': 'a', 'sku': 'oil', 'on_hand': 2, 'reserved': 0}]}
    def call(request):
        return subprocess.run([sys.executable, '-m', 'stock'], input=json.dumps(request), text=True, capture_output=True)
    result = call({'snapshot': doc, 'action': 'transfer', 'warehouse': 'a', 'destination': 'b', 'sku': 'oil', 'quantity': '0.125'})
    assert result.returncode == 0, result.stderr
    data = json.loads(result.stdout)
    assert data['result'] == '0.125'
    assert data['snapshot']['stock'][0]['on_hand'] == '1.875'
    report = call({'snapshot': data['snapshot'], 'action': 'report'})
    assert report.returncode == 0, report.stderr
    assert json.loads(report.stdout)['result'][1] == {'warehouse': 'b', 'sku': 'oil', 'on_hand': '0.125', 'reserved': '0', 'available': '0.125'}
    bad = call({'snapshot': doc, 'action': 'receive', 'warehouse': 'a', 'sku': 'oil', 'quantity': 0.1})
    assert bad.returncode != 0


def test_precision_envelope():
    s = Inventory()
    receive(s, 'a', 'x', '99999999999999.999')
    receive(s, 'a', 'x', '0.001')
    assert s.get('a', 'x') == D('100000000000000')
    assert value_cents(s, 'a', 'x', 99999999) == D('9999999900000000000000')


def test_exact_repeated_arithmetic_and_negative_adjustment():
    s = Inventory()
    for value in ['0.1', '0.2', '0.001', '0.009']:
        receive(s, 'a', 'x', value)
    assert s.get('a', 'x') == D('0.31')
    assert adjust(s, 'a', 'x', '-0.010') == D('0.3')
    assert snapshot.dump(s)['stock'][0]['on_hand'] == '0.3'
