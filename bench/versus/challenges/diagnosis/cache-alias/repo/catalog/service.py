from decimal import Decimal, ROUND_HALF_UP

from .cache import PreviewCache
from .keys import preview_key


class PreviewService:
    def __init__(self, catalog, rates=None, cache=None):
        self.catalog = catalog
        self.rates = {k.upper(): Decimal(str(v)) for k, v in (rates or {"USD": 1}).items()}
        self.cache = cache if cache is not None else PreviewCache()

    def preview(self, merchant, sku, currency="USD", *, use_cache=True):
        currency = currency.upper()
        rate = self.rates[currency]
        key = preview_key(merchant, sku, currency)
        if use_cache:
            result = self.cache.get(key)
            if result is not None:
                return result

        product = self.catalog.get(merchant, sku)
        amount = (product.price_usd * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        result = {"merchant": product.merchant, "sku": product.sku,
                  "name": product.name, "currency": currency, "amount": str(amount)}
        if use_cache:
            self.cache.put(key, result)
        return result.copy()
