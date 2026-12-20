"""Warehouse inventory report, in catalog insertion order."""
def inventory(catalog):
    return [{'id': key, 'name': row['name'], 'stock': catalog.stock.available(key)}
            for key, row in catalog.items.items()]
