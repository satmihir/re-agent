from dataclasses import dataclass
from decimal import Decimal


@dataclass(frozen=True)
class Product:
    merchant: str
    sku: str
    name: str
    price_usd: Decimal


class Catalog:
    def __init__(self, products):
        self._products = {(p.merchant, p.sku): p for p in products}

    def get(self, merchant, sku):
        """Return the exact product, or raise KeyError if it does not exist."""
        return self._products[(merchant, sku)]
