"""Post inbound stock."""
from .quantity import integer


def receive(inventory, warehouse, sku, quantity):
    quantity = integer(quantity)
    inventory.set_counts(warehouse, sku, inventory.get(warehouse, sku) + quantity, inventory.claims(warehouse, sku))
    return inventory.get(warehouse, sku)
