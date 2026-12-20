"""Reserve available quantities and describe the remainder for ordering."""
from .quantity import integer
from .availability import available
from .reservations import reserve


def fulfil(inventory, warehouse, sku, requested):
    requested = integer(requested)
    taken = min(requested, available(inventory, warehouse, sku))
    if taken:
        reserve(inventory, warehouse, sku, taken)
    return {'reserved': taken, 'backorder': requested - taken}
