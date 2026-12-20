"""Split a shipment among warehouses, atomically."""
from .transfer import transfer


def split(inventory, source, sku, destinations):
    # destinations is a sequence of (warehouse, quantity) pairs.
    if not destinations or len({name for name, _ in destinations}) != len(destinations):
        raise ValueError('expected distinct destinations')
    draft = inventory.copy()
    total = 0
    for destination, quantity in destinations:
        total += transfer(draft, source, destination, sku, quantity)
    inventory.replace(draft)
    return total
