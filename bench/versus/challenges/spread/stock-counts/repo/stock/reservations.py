"""Reserve stock for orders and release unused claims."""
from .quantity import integer
from .availability import require_available


def reserve(inventory, warehouse, sku, quantity):
    quantity = integer(quantity)
    require_available(inventory, warehouse, sku, quantity)
    inventory.set_counts(warehouse, sku, inventory.get(warehouse, sku), inventory.claims(warehouse, sku) + quantity)
    return inventory.claims(warehouse, sku)


def release(inventory, warehouse, sku, quantity):
    quantity = integer(quantity)
    claimed = inventory.claims(warehouse, sku)
    if quantity > claimed:
        raise ValueError('insufficient reservation')
    inventory.set_counts(warehouse, sku, inventory.get(warehouse, sku), claimed - quantity)
    return inventory.claims(warehouse, sku)
