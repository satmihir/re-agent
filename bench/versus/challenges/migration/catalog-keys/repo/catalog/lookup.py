"""Point lookups combine item information with current stock and price."""
from .keys import item_key


def lookup(catalog, reference):
    key = item_key(reference)
    row = catalog.items[key]
    return {'id': key, 'name': row['name'], 'stock': catalog.stock.available(key),
            'price_cents': catalog.promotions.price(key, catalog.prices.get(key))}
