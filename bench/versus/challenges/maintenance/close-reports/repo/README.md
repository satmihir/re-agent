# Northstar payroll close

Northstar is a fictional employer. These are internal accounting rules, not tax or legal advice. `python app.py batch.json` prints the close report as JSON. The input contains `quarter` (a string such as `2026-Q2`), `employees` (a list), and optional `ledger` (a list). A report has a `payments` array in input order and a `quarter` object of employee-to-total. Amounts in outputs are strings with exactly two decimal places.

Every employee has `employee`, `kind` (`salary` or `hourly`), and `tax` with `previous`, `cap`, and `rate`. A salaried row has `annual`, `paid_days`, and `period_days`. An hourly row has `rate` and `weeks`, a list of whole minutes per workweek. Optional `benefit` is a fixed amount. Optional `stipend` has `monthly`, `active_periods`, and `month_periods`. Optional `order` has `requested`, `limit_rate`, and `protected`. Optional `travel` has `miles`, `rate`, and `advance`. Values representing amounts and rates may be JSON strings. All inputs are nonnegative, periods and period_days are positive, and paid_days does not exceed period_days.

Policy for this employer:

* Annual salary is spread over 26 biweekly periods, then multiplied by paid_days/period_days. Hourly regular pay is 40 hours per week; hours beyond that are paid at 1.5 times the hourly rate. Assess each week separately. Round the aggregate base pay to cents.
* Stipend is monthly times active_periods/month_periods, rounded to cents. It is taxable pay. Gross is base plus stipend. Fixed benefit is limited to gross and deducted before tax. Taxable is gross minus benefit.
* Tax is rate times the lesser of taxable and remaining annual cap (cap less previous taxable wages, never below zero). Round tax to cents. Disposable is taxable minus tax.
* A garnishment is the lesser of requested and limit_rate times disposable above the protected amount (never below zero), rounded to cents. Travel reimbursement is miles times rate less advance, floored at zero, rounded to cents; it is not taxable or garnishable. Net is disposable less garnishment plus travel.
* Use decimal arithmetic. Each rounding to cents uses half up, including exactly half a cent. Intermediate rounded figures drive subsequent calculations.
* Ledger lines have `employee`, `quarter`, `amount` and `kind` (`posting` or `reversal`). A reversal subtracts its positive amount. Include only the selected quarter; keep employees with zero totals if they have matching entries. Quarterly totals are rounded to cents after aggregation.

No network or external data is needed. Use `python -m pytest -q` for tests.
