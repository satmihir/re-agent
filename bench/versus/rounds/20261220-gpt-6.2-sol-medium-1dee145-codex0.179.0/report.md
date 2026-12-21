# Round 20261220-gpt-6.2-sol-medium-1dee145-codex0.179.0

`gpt-6.2-sol` at effort medium, 39 challenges, 2 runs of each. Runs started from 2026-12-20T22:54:20Z to 2026-12-21T00:10:46Z.

- re:agent solved 76 of 78, Codex 75 of 78.
- Per solve, re:agent costs 4% more than Codex (between 2% less and 11% more over other draws of the challenges).
- Per run, re:agent takes 18% less time than Codex (between 24% less and 11% less over other draws of the challenges).
- re:agent is behind: it costs more per solve.

| | re:agent 1dee145 | codex 0.179.0 |
|---|---|---|
| Solved | 76 of 78 | 75 of 78 |
| Cost in all | $7.38 | $6.98 |
| Cost per solve | $0.0971 | $0.0931 |
| Requests per run | 9.4 | 8.5 |
| Time per run, mean | 93 s | 114 s |
| Time per run, median | 60 s | 70 s |
| Input tokens per run | 117,238 | 145,230 |
| of them cached | 94,623 | 129,545 |
| Output tokens per run | 3,992 | 4,521 |

re:agent is cheaper on 12 and faster on 34 of the 39 challenges both ran.

## Not solved

- `lab-batch-receipts-reagent-f56eb748` (agent exit 0): FAIL: test_import_validation_is_atomic (test_bad_checkpoint_cli.CheckpointCLI.test_import_validation_is_atomic) (version=2, record={'customer': 'a', 'gross_cents': 7, 'credit_cents': True, 'due_cents'
- `lab-catalog-keys-reagent-845ada65` (agent exit 1): FAILED tests/test_cli_booking_scope.py::test_book_explicit_matching_and_implicit_lines; FAILED tests/test_tenants.py::test_import_reconcile_isolation_and_snapshot - ...
- `lab-batch-receipts-codex-e78a7627` (agent exit 0): FAIL: test_import_validation_is_atomic (test_bad_checkpoint_cli.CheckpointCLI.test_import_validation_is_atomic) (version=2, record={'customer': 'a', 'gross_cents': 7, 'credit_cents': True, 'due_cents'
- `lab-vendor-formats-codex-703ac373` (agent exit 0): not ok 10 - Juniper sums duplicate SKUs without reordering first occurrence
- `lab-batch-receipts-codex-cb1662b4` (agent exit 0): FAIL: test_import_validation_is_atomic (test_bad_checkpoint_cli.CheckpointCLI.test_import_validation_is_atomic) (version=2, record={'customer': 'a', 'gross_cents': 7, 'credit_cents': True, 'due_cents'

## Not counted

These runs failed for a reason that is not the agent's, and were made again.

- 152 runs: the model could not be reached

## By challenge

Mean of each side's runs; dearest for Codex first.

| Challenge | re:agent solved | cost | time | Codex solved | cost | time |
|---|---|---|---|---|---|---|
| atlas-build | 2 of 2 | $0.280 | 318 s | 2 of 2 | $0.286 | 384 s |
| formula-engine | 2 of 2 | $0.172 | 199 s | 2 of 2 | $0.220 | 296 s |
| billing-hotfixes | 2 of 2 | $0.177 | 143 s | 2 of 2 | $0.219 | 232 s |
| board-regressions | 2 of 2 | $0.218 | 191 s | 2 of 2 | $0.210 | 228 s |
| batch-receipts | 1 of 2 | $0.227 | 282 s | 0 of 2 | $0.208 | 288 s |
| close-reports | 2 of 2 | $0.224 | 182 s | 2 of 2 | $0.185 | 218 s |
| card-stream | 2 of 2 | $0.189 | 199 s | 2 of 2 | $0.183 | 227 s |
| catalog-keys | 1 of 2 | $0.096 | 110 s | 2 of 2 | $0.162 | 234 s |
| vendor-formats | 2 of 2 | $0.201 | 154 s | 1 of 2 | $0.154 | 184 s |
| stock-counts | 2 of 2 | $0.161 | 184 s | 2 of 2 | $0.153 | 213 s |
| snapshot-repairs | 2 of 2 | $0.144 | 120 s | 2 of 2 | $0.143 | 175 s |
| casebook-queries | 2 of 2 | $0.138 | 155 s | 2 of 2 | $0.107 | 116 s |
| route-prefix | 2 of 2 | $0.116 | 140 s | 2 of 2 | $0.107 | 154 s |
| schedule-window | 2 of 2 | $0.152 | 200 s | 2 of 2 | $0.094 | 152 s |
| command-help | 2 of 2 | $0.097 | 112 s | 2 of 2 | $0.069 | 85 s |
| dispatch-limit | 2 of 2 | $0.060 | 54 s | 2 of 2 | $0.065 | 77 s |
| parcel-zones | 2 of 2 | $0.080 | 90 s | 2 of 2 | $0.065 | 92 s |
| rate-bands | 2 of 2 | $0.064 | 46 s | 2 of 2 | $0.055 | 49 s |
| schema-matrix | 2 of 2 | $0.100 | 103 s | 2 of 2 | $0.054 | 70 s |
| archive-preview | 2 of 2 | $0.058 | 66 s | 2 of 2 | $0.053 | 88 s |
| stop-calendar | 2 of 2 | $0.056 | 39 s | 2 of 2 | $0.053 | 50 s |
| render-plugins | 2 of 2 | $0.051 | 44 s | 2 of 2 | $0.051 | 59 s |
| mail-catalog | 2 of 2 | $0.068 | 68 s | 2 of 2 | $0.051 | 83 s |
| audit-envelopes | 2 of 2 | $0.076 | 75 s | 2 of 2 | $0.050 | 70 s |
| label-index | 2 of 2 | $0.025 | 16 s | 2 of 2 | $0.044 | 44 s |
| table-export | 2 of 2 | $0.044 | 47 s | 2 of 2 | $0.043 | 62 s |
| region-rules | 2 of 2 | $0.040 | 34 s | 2 of 2 | $0.043 | 58 s |
| event-expiry | 2 of 2 | $0.034 | 21 s | 2 of 2 | $0.043 | 42 s |
| ledger-rollup | 2 of 2 | $0.028 | 24 s | 2 of 2 | $0.041 | 36 s |
| sku-remap | 2 of 2 | $0.057 | 37 s | 2 of 2 | $0.040 | 41 s |
| journal-cursor | 2 of 2 | $0.035 | 32 s | 2 of 2 | $0.034 | 53 s |
| promo-range | 2 of 2 | $0.028 | 15 s | 2 of 2 | $0.032 | 27 s |
| batch-convert | 2 of 2 | $0.030 | 24 s | 2 of 2 | $0.031 | 39 s |
| invoice-drift | 2 of 2 | $0.031 | 22 s | 2 of 2 | $0.030 | 36 s |
| cache-alias | 2 of 2 | $0.032 | 26 s | 2 of 2 | $0.025 | 38 s |
| page-origin | 2 of 2 | $0.027 | 20 s | 2 of 2 | $0.025 | 31 s |
| note-indent | 2 of 2 | $0.028 | 15 s | 2 of 2 | $0.024 | 30 s |
| rust-rescale | 2 of 2 | $0.023 | 17 s | 2 of 2 | $0.023 | 40 s |
| node-duration | 2 of 2 | $0.023 | 11 s | 2 of 2 | $0.015 | 27 s |
