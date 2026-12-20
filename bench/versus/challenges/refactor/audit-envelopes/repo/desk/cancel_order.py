"""Cancel an open order with a reason supplied by the desk."""


def cancel_order(book, sink, actor, order_id, reason):
    order = book[order_id]
    if order['status'] != 'open' or not reason:
        raise ValueError('cannot cancel')
    order['status'] = 'cancelled'
    sink.record(actor, 'order.cancelled', f'order:{order_id}', {'reason': reason})
    return order['status']
