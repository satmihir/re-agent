"""Correct stock after damage, discovery, or audit."""
from .quantity import integer
from .availability import require_available


def adjust(inventory, warehouse, sku, delta):
    delta = integer(delta, signed=True)
    if delta < 0:
        require_available(inventory, warehouse, sku, -delta)
    inventory.set_counts(warehouse, sku, inventory.get(warehouse, sku) + delta, inventory.claims(warehouse, sku))
    return inventory.get(warehouse, sku)
