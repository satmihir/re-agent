import pytest

from desk.audit import MemorySink
from desk.place_order import place_order
from desk.cancel_order import cancel_order
from desk.receive_stock import receive_stock
from desk.ship_stock import ship_stock


def test_existing_order_flow():
    sink, book = MemorySink(), {}
    assert place_order(book, sink, 'alice', 'o1', [(2, 125), (1, 50)]) == 300
    assert cancel_order(book, sink, 'bob', 'o1', 'duplicate') == 'cancelled'
    assert [e['action'] for e in sink.events] == ['order.placed', 'order.cancelled']
    assert sink.events[0]['details'] == {'total': 300, 'lines': 2}
    assert sink.events[1]['actor']['id'] == 'bob'


def test_stock_rejection_does_not_emit():
    sink, stock = MemorySink(), {}
    assert receive_stock(stock, sink, 'alice', 'sku1', 5) == 5
    with pytest.raises(ValueError):
        ship_stock(stock, sink, 'alice', 'sku1', 6)
    assert stock == {'sku1': 5}
    assert len(sink.events) == 1
