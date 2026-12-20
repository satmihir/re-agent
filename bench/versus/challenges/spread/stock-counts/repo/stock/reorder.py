"""Reorder shortfalls use available stock, not physical stock."""
from .quantity import integer
from .availability import available


def shortfall(inventory, warehouse, sku, minimum):
    minimum = integer(minimum, zero=True)
    return max(0, minimum - available(inventory, warehouse, sku))
