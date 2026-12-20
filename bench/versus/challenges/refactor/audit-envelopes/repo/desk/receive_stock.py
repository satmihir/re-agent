"""Register a warehouse delivery."""


def receive_stock(stock, sink, actor, sku, units):
    if units <= 0:
        raise ValueError('units must be positive')
    balance = stock.get(sku, 0) + units
    stock[sku] = balance
    sink.record(actor, 'stock.received', f'sku:{sku}', {'units': units, 'balance': balance})
    return balance
