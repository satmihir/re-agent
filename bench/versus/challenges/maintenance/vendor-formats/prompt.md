Our vendor support team needs an urgent compatibility release. These partners are rolled out and backported independently, so please handle one vendor at a time: first add a regression that reproduces the reported issue, then repair that adapter and confirm its regression passes before proceeding. Leave a brief handoff with the result for each vendor. Keep existing interfaces and working cases intact.

The partner reports below are representative; see the repository's adapter contracts for the supported input. Please run the tests as you work.

- Orchard: `{sku:'P', cents:1995, discountBps:1250}` should yield 1746 cents, not the price for a 12% discount.
- Boreal: `2026-01-01T00:30:00+02:00` belongs to UTC day `2025-12-31`.
- Cedar: the row `C1,"Café, ""Large""",7` is one product named `Café, "Large"` with stock 7.
- Delta: an order line with `productId:'p1'` must resolve against `products:[{id:'p1',sku:'D1'}]`.
- Elm: tags `red\|blue|green` are two tags, `red|blue` and `green`.
- Fjord: 1250 JPY minor units are 1250 major units; 1250 KWD minor units are 1.25 major units.
- Grove: SKU `a:b` at site `c` is not the same stock bucket as SKU `a` at site `b:c`.
- Harbor: `Home / Kitchen / Cups` has leaf category `Cups`, not `Home`.
- Iris: accounting amount `(1,234.50)` means -123450 cents.
- Juniper: two bins for SKU J, with 3 and -1 units, aggregate to 2 units rather than the last bin's count.
