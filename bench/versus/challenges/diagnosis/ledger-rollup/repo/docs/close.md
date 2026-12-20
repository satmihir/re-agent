# Close job notes

The export pipeline assigns partitions by posting ID, so the same account can appear in several partitions. Each partition is internally complete and individually reconciles. A close report should have the same totals whether a set of rows arrives in one file or many, or files arrive in a different order. An empty export should produce just the CSV header.

On last month's close, the clearing account had credits in one partition and debits in another. The sum of the two per-file reports did not equal the combined report, even though the job exited successfully. We retained no customer records, but the integration suite builds representative data. The job streams each compressed file into a partition accumulator, then merges and formats the resulting totals.
