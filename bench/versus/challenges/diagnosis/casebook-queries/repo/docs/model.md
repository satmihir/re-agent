# Model and use

Cases belong to a worker and have a status, priority, and a short title. A worker who isn't the owner can be granted access with `case_access`. The owner and grant may both apply, but must not produce duplicate cases or duplicate child records. Grants can be revoked between calls. `contacts` and `attachments` are independent one-to-many relations; joining both without first aggregating multiplies rows. `activities` are append-only with increasing integer IDs: the greatest ID (not lexical message, timestamp or insertion order in a query result) is the latest. Cases with no children still appear in child views with empty results. File details in attachments are just names, not file contents.

The external reference directory simulates a separately deployed service, with a batch API. It is mutable so test clients can check freshness without relying on wall-clock timing. Each single or batch lookup is one service call. A batch returns entries for missing IDs with null values.

The synthetic generator uses multiple owners and statuses, direct grants, overlapping owner grants, absent children and references. It commits once after insertion. It is not a production fixture or a timing benchmark; the number of SELECT statements and remote calls, not elapsed seconds, determine whether the contract is met.
