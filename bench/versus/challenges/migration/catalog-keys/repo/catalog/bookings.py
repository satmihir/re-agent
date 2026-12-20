"""Record an order once; retries with the same demand do not reserve again."""
from .keys import item_key


def book(catalog, order_id, lines):
    order = item_key(order_id)
    totals = {}
    for line in lines:
        key = item_key(line['id'])
        quantity = line['quantity']
        if isinstance(quantity, bool) or not isinstance(quantity, int) or quantity < 1:
            raise ValueError('quantity must be a positive integer')
        totals[key] = totals.get(key, 0) + quantity
    if not totals:
        raise ValueError('empty order')
    if order in catalog.bookings:
        existing = catalog.bookings[order]
        if {x['id']: x['quantity'] for x in existing} != totals:
            raise ValueError('order conflict')
        return [dict(x) for x in existing]
    allocations = catalog.reserve([{'id': key, 'quantity': qty} for key, qty in totals.items()])
    catalog.bookings[order] = [dict(x) for x in allocations]
    return allocations
