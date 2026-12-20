"""Validate an entire order before debiting the stock ledger."""
from .keys import item_key


def reserve(stock, lines):
    needed = {}
    for line in lines:
        key = item_key(line['id'])
        quantity = line['quantity']
        if isinstance(quantity, bool) or not isinstance(quantity, int) or quantity < 1:
            raise ValueError('quantity must be a positive integer')
        needed[key] = needed.get(key, 0) + quantity
    for key, quantity in needed.items():
        if stock.available(key) < quantity:
            raise ValueError('insufficient stock')
    for key, quantity in needed.items():
        stock.take(key, quantity)
    return [{'id': key, 'quantity': quantity} for key, quantity in needed.items()]
