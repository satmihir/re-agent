import pytest

from stock import Inventory
from stock.receiving import receive
from stock.returns import accept_return
from stock.reservations import reserve, release
from stock.allocation import allocate, ship_reserved
from stock.availability import available
from stock.fulfilment import fulfil
from stock.reorder import shortfall
from stock.adjustments import adjust
from stock.stocktake import stocktake
from stock.packing import pack
from stock.costing import value_cents
from stock.report import rows


def test_inventory_workflow():
    stock = Inventory()
    assert receive(stock, 'north', 'flour', 12) == 12
    assert reserve(stock, 'north', 'flour', 3) == 3
    assert available(stock, 'north', 'flour') == 9
    assert allocate(stock, 'north', 'flour', 4) == 4
    assert release(stock, 'north', 'flour', 1) == 2
    assert ship_reserved(stock, 'north', 'flour', 2) == 2
    assert accept_return(stock, 'north', 'flour', 1) == 7
    assert value_cents(stock, 'north', 'flour', 125) == 875
    assert shortfall(stock, 'north', 'flour', 10) == 3
    assert rows(stock) == [{'warehouse': 'north', 'sku': 'flour', 'on_hand': 7, 'reserved': 0, 'available': 7}]


def test_fulfil_backorder_and_counting():
    stock = Inventory()
    receive(stock, 'A', 'bolt', 6)
    assert fulfil(stock, 'A', 'bolt', 8) == {'reserved': 6, 'backorder': 2}
    with pytest.raises(ValueError):
        stocktake(stock, 'A', 'bolt', 5)
    assert stock.get('A', 'bolt') == 6
    release(stock, 'A', 'bolt', 2)
    assert stocktake(stock, 'A', 'bolt', 5) == -1
    assert adjust(stock, 'A', 'bolt', 2) == 7
    with pytest.raises(ValueError):
        adjust(stock, 'A', 'bolt', -4)
    assert stock.get('A', 'bolt') == 7


def test_pack_exact_and_invalid_values():
    assert pack({'a': 2, 'b': 3}, {'b': 3, 'a': 2}) == 5
    with pytest.raises(ValueError):
        pack({'a': 2}, {'a': 1})
    stock = Inventory()
    for bad in [True, -1, 0, 'bad']:
        with pytest.raises(ValueError):
            receive(stock, 'A', 'a', bad)
    assert stock.get('A', 'a') == 0


def test_reservations_and_allocations_are_isolated_by_location():
    stock = Inventory()
    receive(stock, 'west', 'rice', 4)
    receive(stock, 'east', 'rice', 3)
    reserve(stock, 'west', 'rice', 3)
    with pytest.raises(ValueError):
        allocate(stock, 'west', 'rice', 2)
    with pytest.raises(ValueError):
        release(stock, 'east', 'rice', 1)
    assert allocate(stock, 'east', 'rice', 2) == 2
    assert stock.get('west', 'rice') == 4
    assert stock.claims('west', 'rice') == 3
    assert stock.get('east', 'rice') == 1
    assert shortfall(stock, 'west', 'rice', 0) == 0
    assert [r['warehouse'] for r in rows(stock)] == ['east', 'west']


def test_empty_and_zero_count():
    stock = Inventory()
    assert stocktake(stock, 'A', 'x', 0) == 0
    assert available(stock, 'A', 'x') == 0
    assert fulfil(stock, 'A', 'x', 2) == {'reserved': 0, 'backorder': 2}
    assert pack({}, {}) == 0
