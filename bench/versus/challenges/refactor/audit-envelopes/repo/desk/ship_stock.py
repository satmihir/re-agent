"""Ship stock without allowing a negative balance."""


def ship_stock(stock, sink, actor, sku, units):
    available = stock.get(sku, 0)
    if units <= 0 or units > available:
        raise ValueError('insufficient stock')
    balance = available - units
    stock[sku] = balance
    sink.record(actor, 'stock.shipped', f'sku:{sku}', {'units': units, 'balance': balance})
    return balance
