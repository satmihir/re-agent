# Vendor feed adapters

`convert(vendor, input)` in `index.js` routes a decoded partner payload to an
adapter. `node cli.js VENDOR INPUT.json` prints its JSON output. The adapters
run offline and intentionally keep partner-specific representations local.
Run `node --test` to execute the existing checks.

The release only needs to support the well-formed input described here; the
existing return shapes and row order are part of the integration contract.

* Orchard: integer `cents` (0..1000000000) and integer `discountBps` (0..10000);
  round the discounted result to the nearest cent, half up. Missing discount
  is zero. Return the original SKU, cents, and USD currency.
* Boreal: `at` is an ISO timestamp with `Z` or a numeric offset. `day` is the
  UTC calendar date (YYYY-MM-DD); retain SKU and units. Invalid dates throw.
* Cedar: one CSV record, no record terminator, three fields `sku,title,stock`.
  Fields may be quoted with `"`; inside a quoted field a literal quote is
  doubled. Quoted fields can contain commas, CR/LF and Unicode. Stock converts
  to a number. Inputs are well-formed.
* Delta: each order line has `quantity`, and either its own `sku` or a
  `productId` that references an object in `products` by `id`; explicit SKU
  wins. Keep line order, throw if a reference cannot be resolved.
* Elm: `tags` is a pipe-delimited string; `\|` is a literal pipe and `\\` a
  literal backslash. Empty input denotes no tags; empty entries in a nonempty
  list are preserved. A backslash always precedes a pipe or backslash.
* Fjord: integer `amount` is in minor units. USD and EUR have two decimal
  places, JPY zero and KWD three. Other currency codes use two. Return amount
  in major units and retain the currency and SKU.
* Grove: sum units for exactly matching `(sku, site)` pairs; strings may
  contain colons. Preserve order of first appearance of each pair.
* Harbor: `category` is a slash-delimited hierarchy; strip whitespace and
  discard empty components. `path` is root-first and `category` is its leaf,
  or empty string if there are no components.
* Iris: `amount` is a decimal string with at most two fractional digits,
  optional comma grouping and optional accounting parentheses for negatives.
  Return signed integer cents and preserve `invoice`.
* Juniper: rows are per-bin stocks; sum all signed units for identical SKU
  and return one row per SKU in order of first appearance.
