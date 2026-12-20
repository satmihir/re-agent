# Regional settlement fee quotes

The settlement desk uses this offline lookup to price a transaction using the customer's jurisdiction, account class, monthly settled volume and transaction value. `python -m fees.quote REGION ACCOUNT YYYY-MM-DD MONTHLY_CENTS TRANSACTION_CENTS` prints a fee in cents. For example, `python -m fees.quote Alder business 2026-03-31 1000000 100000` returns `340` under the previous schedule.

`fees/rates.json` is the maintained schedule. Each jurisdiction has three account classes, four volume bands and one or more effective versions. Dates are inclusive start dates; the newest version not later than the quote date applies. The band start amounts are inclusive in integer cents, the next start is exclusive, and the last band is unbounded. The chosen basis-point rate applies to the entire transaction amount, not incrementally. Round nonnegative cents to nearest integer, with exact halves rounded up. Values before the first effective date, unsupported regions/accounts, negative or non-integer monetary amounts are rejected. Region and account names are exact and case-sensitive.

The JSON descriptions help operations reconcile policy notices; they do not affect calculation. Run `python -m pytest -q` for the public checks. No services or packages beyond pytest are needed.
