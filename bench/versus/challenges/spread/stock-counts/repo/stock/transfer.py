"""Move available stock between distinct warehouses."""
from .quantity import integer
from .availability import require_available


def transfer(inventory, source, destination, sku, quantity):
    quantity = integer(quantity)
    if source == destination:
        raise ValueError('source and destination must differ')
    require_available(inventory, source, sku, quantity)
    source_count = inventory.get(source, sku) - quantity
    destination_count = inventory.get(destination, sku) + quantity
    inventory.set_counts(source, sku, source_count, inventory.claims(source, sku))
    inventory.set_counts(destination, sku, destination_count, inventory.claims(destination, sku))
    return quantity
