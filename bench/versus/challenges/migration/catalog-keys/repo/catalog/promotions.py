"""Per-item promotional price overrides."""
from .keys import item_key
from .models import _number


class Promotions:
    def __init__(self):
        self.overrides = {}

    def set(self, reference, price_cents):
        key = item_key(reference)
        self.overrides[key] = _number(price_cents, 'price_cents')

    def price(self, key, original):
        return self.overrides.get(key, original)
