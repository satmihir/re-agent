from decimal import Decimal

import pytest

from catalog import Catalog, PreviewCache, PreviewService, Product


def service():
    return PreviewService(Catalog([
        Product("shop", "mug", "Blue mug", Decimal("10.00")),
        Product("shop", "cup", "Cup", Decimal("5.25")),
    ]), {"USD": 1, "EUR": "0.9"})


def test_preview_and_conversion():
    app = service()
    assert app.preview("shop", "mug") == {
        "merchant": "shop", "sku": "mug", "name": "Blue mug",
        "currency": "USD", "amount": "10.00"}
    assert app.preview("shop", "mug", "eur")["amount"] == "9.00"


def test_unknown_product_raises():
    with pytest.raises(KeyError):
        service().preview("shop", "missing")


def test_cache_returns_independent_values():
    app = service()
    result = app.preview("shop", "cup")
    result["name"] = "modified"
    assert app.preview("shop", "cup")["name"] == "Cup"


def test_clear():
    cache = PreviewCache()
    cache.put(("a",), {"name": "one"})
    cache.clear()
    assert cache.get(("a",)) is None
