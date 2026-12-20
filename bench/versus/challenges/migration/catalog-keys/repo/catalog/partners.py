"""Partner feed maps partner SKUs to the desk's item ids."""
import csv
from .keys import item_key


class Partners:
    def __init__(self, catalog):
        self.catalog = catalog
        self.mappings = {}

    def import_file(self, path):
        with open(path, newline='', encoding='utf-8') as stream:
            rows = list(csv.DictReader(stream))
        pending = {}
        for row in rows:
            partner = item_key(row['partner'])
            sku = item_key(row['sku'])
            key = item_key(row['id'])
            self.catalog.lookup(key)
            pending[(partner, sku)] = key
        self.mappings.update(pending)

    def export(self, partner):
        partner = item_key(partner)
        result = []
        for (name, sku), key in self.mappings.items():
            if name == partner:
                item = self.catalog.lookup(key)
                result.append({'partner': name, 'sku': sku, 'id': key,
                               'stock': item['stock'], 'price_cents': item['price_cents']})
        return result

    def records(self):
        return [{'partner': partner, 'sku': sku, 'id': key}
                for (partner, sku), key in self.mappings.items()]

    def restore(self, rows):
        for row in rows:
            partner = item_key(row['partner'])
            sku = item_key(row['sku'])
            key = item_key(row['id'])
            self.catalog.lookup(key)
            self.mappings[(partner, sku)] = key
