"""Create an order from positive quantities and integer unit prices."""


def place_order(book, sink, actor, order_id, lines):
    if order_id in book or not lines or any(q <= 0 or price < 0 for q, price in lines):
        raise ValueError('invalid order')
    total = sum(q * price for q, price in lines)
    book[order_id] = {'status': 'open', 'total': total}
    sink.record(actor, 'order.placed', f'order:{order_id}', {'total': total, 'lines': len(lines)})
    return total
