# Billing reconciliation

Partner exports are JSON documents with an invoice number, discount percentage, partner total and items. Quantities are positive in the feed: `type` determines whether the line is a sale or return. Prices and totals are decimal strings in major currency units. Discounts are percentages, not fractions. Pricing rounds each discounted line to cents before summing; reconciliation retains the partner total and reports our total less theirs.

Run `python -m billing.report examples/return.json` to inspect an export. Run tests with `python -m pytest -q`.
