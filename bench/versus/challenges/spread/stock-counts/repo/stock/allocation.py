"""Consume unreserved stock or ship previously reserved stock."""
from .quantity import integer
from .availability import require_available


def allocate(inventory, warehouse, sku, quantity):
    quantity = integer(quantity)
    require_available(inventory, warehouse, sku, quantity)
    inventory.set_counts(warehouse, sku, inventory.get(warehouse, sku) - quantity, inventory.claims(warehouse, sku))
    return quantity


def ship_reserved(inventory, warehouse, sku, quantity):
    quantity = integer(quantity)
    claimed = inventory.claims(warehouse, sku)
    if quantity > claimed:
        raise ValueError('insufficient reservation')
    inventory.set_counts(warehouse, sku, inventory.get(warehouse, sku) - quantity, claimed - quantity)
    return quantity
