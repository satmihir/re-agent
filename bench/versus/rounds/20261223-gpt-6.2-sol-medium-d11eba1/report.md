# Round 20261223-gpt-6.2-sol-medium-d11eba1

`gpt-6.2-sol` at effort medium, 39 challenges, 2 runs of each. Runs started from 2026-12-20T22:54:20Z to 2026-12-23T21:20:55Z.

- re:agent solved 78 of 78, Codex 75 of 78.
- Per solve, re:agent costs 12% less than Codex (between 18% less and 6% less over other draws of the challenges).
- Per run, re:agent takes 9% less time than Codex (between 14% less and 4% less over other draws of the challenges).
- re:agent is level or ahead on solves, cost and time.
- Codex's runs are those of round 20261220-gpt-6.2-sol-medium-1dee145-codex0.179.0, not made beside the others.

| | re:agent d11eba1 | codex 0.179.0 |
|---|---|---|
| Solved | 78 of 78 | 75 of 78 |
| Cost in all | $6.40 | $6.98 |
| Cost per solve | $0.0820 | $0.0931 |
| Requests per run | 9.5 | 8.5 |
| Time per run, mean | 104 s | 114 s |
| Time per run, median | 72 s | 70 s |
| Input tokens per run | 124,779 | 145,230 |
| of them cached | 110,497 | 129,545 |
| Output tokens per run | 4,238 | 4,521 |

re:agent is cheaper on 28 and faster on 30 of the 39 challenges both ran.

## Not solved

- `lab-batch-receipts-codex-e78a7627` (agent exit 0): FAIL: test_import_validation_is_atomic (test_bad_checkpoint_cli.CheckpointCLI.test_import_validation_is_atomic) (version=2, record={'customer': 'a', 'gross_cents': 7, 'credit_cents': True, 'due_cents'
- `lab-vendor-formats-codex-703ac373` (agent exit 0): not ok 10 - Juniper sums duplicate SKUs without reordering first occurrence
- `lab-batch-receipts-codex-cb1662b4` (agent exit 0): FAIL: test_import_validation_is_atomic (test_bad_checkpoint_cli.CheckpointCLI.test_import_validation_is_atomic) (version=2, record={'customer': 'a', 'gross_cents': 7, 'credit_cents': True, 'due_cents'

## Not counted

These runs failed for a reason that is not the agent's, and were made again.

- 76 runs: the model could not be reached

## By challenge

Mean of each side's runs; dearest for Codex first.

| Challenge | re:agent solved | cost | time | Codex solved | cost | time |
|---|---|---|---|---|---|---|
| atlas-build | 2 of 2 | $0.269 | 370 s | 2 of 2 | $0.286 | 384 s |
| formula-engine | 2 of 2 | $0.157 | 203 s | 2 of 2 | $0.220 | 296 s |
| billing-hotfixes | 2 of 2 | $0.182 | 192 s | 2 of 2 | $0.219 | 232 s |
| board-regressions | 2 of 2 | $0.198 | 226 s | 2 of 2 | $0.210 | 228 s |
| batch-receipts | 2 of 2 | $0.202 | 281 s | 0 of 2 | $0.208 | 288 s |
| close-reports | 2 of 2 | $0.158 | 192 s | 2 of 2 | $0.185 | 218 s |
| card-stream | 2 of 2 | $0.198 | 260 s | 2 of 2 | $0.183 | 227 s |
| catalog-keys | 2 of 2 | $0.175 | 230 s | 2 of 2 | $0.162 | 234 s |
| vendor-formats | 2 of 2 | $0.120 | 157 s | 1 of 2 | $0.154 | 184 s |
| stock-counts | 2 of 2 | $0.156 | 210 s | 2 of 2 | $0.153 | 213 s |
| snapshot-repairs | 2 of 2 | $0.099 | 111 s | 2 of 2 | $0.143 | 175 s |
| casebook-queries | 2 of 2 | $0.118 | 147 s | 2 of 2 | $0.107 | 116 s |
| route-prefix | 2 of 2 | $0.114 | 152 s | 2 of 2 | $0.107 | 154 s |
| schedule-window | 2 of 2 | $0.112 | 166 s | 2 of 2 | $0.094 | 152 s |
| command-help | 2 of 2 | $0.068 | 90 s | 2 of 2 | $0.069 | 85 s |
| dispatch-limit | 2 of 2 | $0.051 | 72 s | 2 of 2 | $0.065 | 77 s |
| parcel-zones | 2 of 2 | $0.072 | 98 s | 2 of 2 | $0.065 | 92 s |
| rate-bands | 2 of 2 | $0.047 | 40 s | 2 of 2 | $0.055 | 49 s |
| schema-matrix | 2 of 2 | $0.083 | 99 s | 2 of 2 | $0.054 | 70 s |
| archive-preview | 2 of 2 | $0.048 | 69 s | 2 of 2 | $0.053 | 88 s |
| stop-calendar | 2 of 2 | $0.042 | 39 s | 2 of 2 | $0.053 | 50 s |
| render-plugins | 2 of 2 | $0.038 | 47 s | 2 of 2 | $0.051 | 59 s |
| mail-catalog | 2 of 2 | $0.066 | 95 s | 2 of 2 | $0.051 | 83 s |
| audit-envelopes | 2 of 2 | $0.057 | 73 s | 2 of 2 | $0.050 | 70 s |
| label-index | 2 of 2 | $0.026 | 26 s | 2 of 2 | $0.044 | 44 s |
| table-export | 2 of 2 | $0.030 | 45 s | 2 of 2 | $0.043 | 62 s |
| region-rules | 2 of 2 | $0.037 | 44 s | 2 of 2 | $0.043 | 58 s |
| event-expiry | 2 of 2 | $0.030 | 28 s | 2 of 2 | $0.043 | 42 s |
| ledger-rollup | 2 of 2 | $0.024 | 28 s | 2 of 2 | $0.041 | 36 s |
| sku-remap | 2 of 2 | $0.044 | 41 s | 2 of 2 | $0.040 | 41 s |
| journal-cursor | 2 of 2 | $0.026 | 34 s | 2 of 2 | $0.034 | 53 s |
| promo-range | 2 of 2 | $0.016 | 21 s | 2 of 2 | $0.032 | 27 s |
| batch-convert | 2 of 2 | $0.022 | 27 s | 2 of 2 | $0.031 | 39 s |
| invoice-drift | 2 of 2 | $0.018 | 24 s | 2 of 2 | $0.030 | 36 s |
| cache-alias | 2 of 2 | $0.025 | 29 s | 2 of 2 | $0.025 | 38 s |
| page-origin | 2 of 2 | $0.019 | 25 s | 2 of 2 | $0.025 | 31 s |
| note-indent | 2 of 2 | $0.016 | 17 s | 2 of 2 | $0.024 | 30 s |
| rust-rescale | 2 of 2 | $0.019 | 22 s | 2 of 2 | $0.023 | 40 s |
| node-duration | 2 of 2 | $0.014 | 14 s | 2 of 2 | $0.015 | 27 s |
