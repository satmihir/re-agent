"""Reconcile a physical count with the book."""
from .quantity import integer


def stocktake(inventory, warehouse, sku, physical):
    physical = integer(physical, zero=True)
    before = inventory.get(warehouse, sku)
    inventory.set_counts(warehouse, sku, physical, inventory.claims(warehouse, sku))
    return physical - before
