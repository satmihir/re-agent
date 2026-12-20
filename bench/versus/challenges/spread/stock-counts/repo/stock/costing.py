"""Simple stock valuation at a supplied unit cost in integer cents."""


def value_cents(inventory, warehouse, sku, cents_per_unit):
    if isinstance(cents_per_unit, bool) or not isinstance(cents_per_unit, int) or cents_per_unit < 0:
        raise ValueError('unit cost must be non-negative integer cents')
    return inventory.get(warehouse, sku) * cents_per_unit
