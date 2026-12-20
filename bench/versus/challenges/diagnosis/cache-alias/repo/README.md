# Catalog previews

The catalog service renders a small price preview for an exact merchant and SKU. Merchants supply SKUs and their capitalization is preserved: `A-1` and `a-1` may designate different products. Merchant identifiers also come from the caller and are case-sensitive. Currency codes, in contrast, are ISO-like codes interpreted case-insensitively.

`PreviewService` composes a `Catalog` with a `PreviewCache`. The catalog holds immutable product records and prices in USD; the service converts to supported currencies using configured rates. A caller may bypass caching via `use_cache=False`. Construct a new service or clear its cache when changing catalog data or rates.

Run tests with `python -m pytest -q`.
