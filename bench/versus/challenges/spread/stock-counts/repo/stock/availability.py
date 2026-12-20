"""Available-to-promise excludes reservations."""


def available(inventory, warehouse, sku):
    return inventory.get(warehouse, sku) - inventory.claims(warehouse, sku)


def require_available(inventory, warehouse, sku, quantity):
    if quantity > available(inventory, warehouse, sku):
        raise ValueError('insufficient available stock')
