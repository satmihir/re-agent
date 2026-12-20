"""Move stock between two separately stocked items, with an audit event."""
from .keys import item_key


def transfer(catalog, source, destination, quantity):
    src = item_key(source)
    dst = item_key(destination)
    if src == dst:
        raise ValueError('source and destination are the same')
    if isinstance(quantity, bool) or not isinstance(quantity, int) or quantity < 1:
        raise ValueError('quantity must be a positive integer')
    catalog.lookup(src)
    catalog.lookup(dst)
    if catalog.stock.available(src) < quantity:
        raise ValueError('insufficient stock')
    catalog.stock.take(src, quantity)
    catalog.stock.add(dst, quantity)
    event = {'action': 'transfer', 'source': src, 'destination': dst, 'quantity': quantity}
    catalog.audit.events.append(event)
    return dict(event)
