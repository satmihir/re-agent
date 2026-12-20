"""Sell-side price list reflects active item promotions."""
def price_list(catalog):
    return [{'id': key, 'price_cents': catalog.promotions.price(key, catalog.prices.get(key))}
            for key in catalog.items]
