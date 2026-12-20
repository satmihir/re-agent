"""Compare a proposed packing list with an order's requirements."""
from .quantity import integer


def pack(order, packed):
    # Both arguments map SKUs to positive quantities. No missing or extra items.
    required = {sku: integer(qty) for sku, qty in order.items()}
    actual = {sku: integer(qty) for sku, qty in packed.items()}
    if required != actual:
        raise ValueError('packing list does not match order')
    return sum(actual.values())
