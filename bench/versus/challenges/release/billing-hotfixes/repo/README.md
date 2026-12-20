# Ledgerline billing console

Ledgerline is an offline USD billing application used by a service desk. Order exports are imported into immutable `Invoice`/`Line` records, priced with volume discounts and tax, and stored with a collection ledger. The desktop console uses the same package as the CLI. There are no third-party dependencies. Run `python -m unittest discover -s tests -v` from the repository root.

## Boundaries

* `billing.importer.read_invoices(text)` parses the fixed CSV columns shown in `fixtures/orders.csv`; quoted CSV and interleaved invoice rows are supported. Every row for an invoice must agree on customer and issued date. `write_invoices` is the reverse format.
* `billing.models.Invoice.from_dict` and `Line.from_dict` accept JSON-style dictionaries; model `.to_dict()` returns data safe to modify. Quantities are positive whole units, unit prices nonnegative integer cents; adjustment cents may be signed. Customer and record IDs use letters, digits, `_`, `-`, `.`.
* `billing.pricing.quote(invoice, tiers, tax_basis_points)` selects the highest qualifying tier by gross subtotal. A tier has `id`, `minimum_cents`, `basis_points`. Discounts are one global percentage of gross; allocate the discount across gross line weights before taxing each taxable net line independently. The returned breakdown is in cents. Invoice adjustment is applied after tax and is allowed to create a negative total/customer credit.
* `billing.money.percent` and `round_ratio` round a rational cent amount to the nearest integer cent, with exact halves **away from zero**; no float or rounding per intermediate allocation share. Tax and discount rates are integer basis points in 0..10000. `allocation.allocate` uses floor shares, then hands remaining cents to the largest fractional remainders, ties by ascending line id. It preserves the allocated total exactly.
* `billing.proration.Period` represents half-open local calendar dates `[start,end)`; `prorate` uses the intersection's actual days divided by the billing period's actual days, rounding once. The same rules apply to negative credit amounts; no timezone or DST conversion is involved.
* `billing.ledger.Ledger` records positive captures and refunds by payment ID, with operation idempotency keys. Exact retries return the original result; a key reused for a different request is an error and must not mutate the ledger. A refund may not exceed the remaining amount on **its payment**, not the invoice. Snapshots preserve the journal so retries remain safe across restarts.
* `billing.retries.RetryQueue.due(now)` includes jobs whose `next_at` equals now; retries are ordered by next time and id. `billing.statements.statement` uses `[start,end)` dates, independently includes invoice, payment and refund activity for the requested customer, and returns signed amount due.
* `billing.store.Archive` persists versioned JSON via atomic replace. Its next `INV-N` id is one greater than the largest numeric suffix, or `INV-1` when no such ids exist. Non-numeric identifiers are ignored. `BillingService` integrates import, quotes, ledger, statements, staging and reconciliation; it does not alter its archive when staging a batch.

## Operator interface

`python -m billing import fixtures/orders.csv` emits imported invoice objects. `python -m billing quote fixtures/quote.json` reads `{invoice, tiers, tax_basis_points}` and emits a quote. `python -m billing statement ARCHIVE CUSTOMER START END`, `receipt ARCHIVE INVOICE_ID`, `reconcile ARCHIVE`, and `next-id ARCHIVE` emit JSON. Errors result in a nonzero exit. Money strings in CSV are decimal USD with at most two fractional digits; internal numbers are integer cents. `render.py` produces text or CSV without redoing accounting arithmetic.

## History

The first installation had one settlement CSV per day and no refund API. Later releases added interleaved files, payment retries, partial refunds, staged batch import and durable archives. Legacy exports still circulate in customer systems; preserve the documented data and public entrypoints when correcting a release.
