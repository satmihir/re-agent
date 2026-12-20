# Operational notes

The original order desk exported one invoice per file; batch staging was added when partners began sending interleaved rows. A CSV import is validated completely before it is added to the archive. Never repair invalid invoice headers or tax flags by guessing.

The billing service started with one payment per invoice. Partial captures and partial refunds were introduced to support cards with daily limits. A retry journal is persisted with the ledger so a repeated gateway request remains safe after a restart. Reconciliation reports exceptional balances but does not silently alter historical events.

The first proration reports counted printed dates. The calculation API, in contrast, uses half-open ranges: the final date is the next period's opening day. Credits retain their sign in statements, and the operator can review negative balances through reconciliation.
