# Stock counts

A small warehouse inventory library. Stock is stored by `(warehouse, sku)`; a reservation is a claim against stock at that location. Available-to-promise is on-hand less reserved. Operations are in the `stock` package and work with `Inventory` objects. Counts are whole units.

- `receive`, `reserve`, `release`, `allocate`, `transfer`, and `adjust` mutate stock. Availability prevents consuming reserved stock. `ship_reserved` consumes a reservation and on-hand together. Transfer moves only available stock.
- `split` takes several positive quantities from one source into distinct destinations; `pack` checks a packing list against an order; `fulfil` reserves what's available and reports a backorder for the rest.
- `stocktake` sets a physical count, refusing counts below reserved. `returns` receives sellable returns. `reorder` and `report` summarize stock.
- `movements` imports and exports CSV movements with header `action,warehouse,sku,quantity,destination` (`receive`, `adjust`, or `transfer`). `snapshot` stores inventory as JSON arrays of `{warehouse, sku, on_hand, reserved}` rows. A legacy snapshot is included under `tests/data`.
- `python -m stock` accepts one JSON request on stdin with `snapshot` (the snapshot object), `action`, and operation-specific fields. It emits a JSON object containing the updated snapshot and a result. Supported actions: receive, reserve, release, allocate, transfer, adjust, stocktake, report.

Run the existing tests offline with `python -m pytest -q`.
