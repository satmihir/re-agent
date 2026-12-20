# Ledger close reports

The close job reads gzip-compressed CSV transaction exports and produces net minor-unit balances by account and currency. Each row is a signed posting: positive is credit and negative is debit. The export is split into independent partitions for delivery, not by account. An account can therefore occur in any number of files. Every row counts, even if references repeat; upstream has already deduplicated postings. Currency totals must not be combined. Amounts are integer minor units so no floating point rounding is involved.

Run `python -m ledger.report path/to/partition1.csv.gz path/to/partition2.csv.gz` to print the report as CSV. `python -m pytest -v` runs the integration and unit tests; the integration suite synthesizes compressed partitions to exercise realistic close volumes without checking customer data into the repository. No network or external services are needed.

Operations notes and the observed discrepancy are in `docs/close.md`.
