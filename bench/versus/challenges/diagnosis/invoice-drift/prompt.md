Our reconciliation report sometimes flags a one-cent difference on invoices with a return. For example, the sample batch in `examples/return.json` should reconcile to 0.10, but reports 0.11. Ordinary sales and undiscounted returns look fine. Please investigate and fix the calculation; other customers use this same import path.

The billing agreement applies the discount to each signed line amount, then rounds each line to cents with half cents away from zero, before adding the lines. The partner total is already rounded. Don't change the partner's value or hide differences in the report.
