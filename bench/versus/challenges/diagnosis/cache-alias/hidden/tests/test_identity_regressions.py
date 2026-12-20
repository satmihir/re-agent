from decimal import Decimal

import pytest
from catalog import Catalog, PreviewService, Product


class CountingCatalog(Catalog):
    def __init__(self, products):
        super().__init__(products)
        self.calls = 0

    def get(self, merchant, sku):
        self.calls += 1
        return super().get(merchant, sku)


def make_service():
    catalog = CountingCatalog([
        Product("Shop", "Tea-XL", "Black tea", Decimal("12.35")),
        Product("Shop", "tea-xl", "Green tea", Decimal("8.25")),
        Product("shop", "Tea-XL", "Other merchant", Decimal("4.00")),
        Product("Shop", "Straße", "Street", Decimal("3.00")),
        Product("Shop", "STRASSE", "Road", Decimal("7.00")),
    ])
    return PreviewService(catalog, {"USD": 1, "EUR": "0.8"}), catalog


@pytest.mark.parametrize("first,second", [
    (("Shop", "Tea-XL"), ("Shop", "tea-xl")),
    (("Shop", "tea-xl"), ("Shop", "Tea-XL")),
    (("Shop", "Tea-XL"), ("shop", "Tea-XL")),
    (("Shop", "Straße"), ("Shop", "STRASSE")),
])
def test_distinct_identities_match_uncached(first, second):
    app, _ = make_service()
    expected = [app.preview(*args, use_cache=False) for args in (first, second)]
    assert [app.preview(*args) for args in (first, second)] == expected
    assert [app.preview(*args) for args in (second, first)] == expected[::-1]


def test_missing_does_not_alias_existing():
    app, _ = make_service()
    app.preview("Shop", "Tea-XL")
    with pytest.raises(KeyError):
        app.preview("SHOP", "TEA-XL")


def test_reuse_currency_and_bypass():
    app, catalog = make_service()
    first = app.preview("Shop", "Tea-XL", "eur")
    assert app.preview("Shop", "Tea-XL", "EUR") == first
    assert catalog.calls == 1
    assert app.preview("Shop", "Tea-XL", "eur", use_cache=False) == first
    assert catalog.calls == 2
    assert app.preview("Shop", "Tea-XL", "usd")["amount"] == "12.35"
    assert catalog.calls == 3
