"""Versioned persistence of catalog, desk state, and partner mappings."""
import json


def dump_snapshot(catalog, path):
    data = {'version': 1,
            'items': [{'id': key, 'name': row['name'],
                       'stock': catalog.stock.available(key), 'price_cents': catalog.prices.get(key)}
                      for key, row in catalog.items.items()],
            'promotions': dict(catalog.promotions.overrides),
            'audit': catalog.audit.export(), 'partners': catalog.partners.records(),
            'bookings': catalog.bookings}
    with open(path, 'w', encoding='utf-8') as stream:
        json.dump(data, stream)


def load_snapshot(path):
    from .app import Catalog
    with open(path, encoding='utf-8') as stream:
        data = json.load(stream)
    if data.get('version', 1) != 1:
        raise ValueError('unsupported snapshot version')
    catalog = Catalog(data['items'])
    for key, price in data.get('promotions', {}).items():
        catalog.set_promotion(key, price)
    catalog.audit.events = list(data.get('audit', []))
    catalog.partners.restore(data.get('partners', []))
    catalog.bookings = dict(data.get('bookings', {}))
    return catalog


def merge_snapshot(catalog, path):
    incoming = load_snapshot(path)
    for order, lines in incoming.bookings.items():
        if order in catalog.bookings and catalog.bookings[order] != lines:
            raise ValueError('order conflict')
    for key, row in incoming.items.items():
        catalog.items[key] = dict(row)
        catalog.stock.quantities[key] = incoming.stock.available(key)
        catalog.prices.amounts[key] = incoming.prices.get(key)
    catalog.promotions.overrides.update(incoming.promotions.overrides)
    catalog.partners.mappings.update(incoming.partners.mappings)
    catalog.bookings.update(incoming.bookings)
    catalog.audit.events.extend(incoming.audit.export())
