# Supplier catalog

The order gateway accepts the supplier name and exact supplier SKU, then resolves the customer-facing catalog ID, name and warehouse bin. `src/catalog.js` reads the supplier mapping exports in `data/` on startup. An export can have several rows for one catalog ID when a supplier changes a code; keep the old reference for historic orders. Codes are case-sensitive and are scoped to one supplier. The supplier column is implicit in each export.

CSV fields are `supplier_sku,catalog_id,display_name,stock_bin`. Fields follow normal CSV quoting rules. Treat a row's ID, display name and stock bin as a single product identity; matching display names alone do not imply the same product. Warehouse bins are internal and must not change just because a supplier changes a code.

The API is `loadCatalog()` and `catalog.resolve(supplier, sku)`, returning an object or `null`. Use `node --test` for the local tests.
