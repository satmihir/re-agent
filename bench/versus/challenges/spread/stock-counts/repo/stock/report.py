"""Stable, sorted view of stock for operator dashboards."""
from .availability import available


def rows(inventory):
    return [{'warehouse': warehouse, 'sku': sku,
             'on_hand': inventory.get(warehouse, sku),
             'reserved': inventory.claims(warehouse, sku),
             'available': available(inventory, warehouse, sku)}
            for warehouse, sku in sorted(inventory.on_hand)]
