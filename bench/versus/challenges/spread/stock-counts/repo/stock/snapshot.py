"""JSON-compatible inventory snapshots."""
import json
from .inventory import Inventory


def dump(inventory):
    return {'version': 1, 'stock': [
        {'warehouse': w, 'sku': s, 'on_hand': inventory.get(w, s), 'reserved': inventory.claims(w, s)}
        for w, s in sorted(inventory.on_hand)]}


def load(document):
    if document.get('version') != 1 or not isinstance(document.get('stock'), list):
        raise ValueError('invalid snapshot')
    inventory = Inventory()
    for item in document['stock']:
        inventory.set_counts(item['warehouse'], item['sku'], item['on_hand'], item.get('reserved', 0))
    return inventory


def dumps(inventory):
    return json.dumps(dump(inventory), sort_keys=True)


def loads(text):
    return load(json.loads(text))
