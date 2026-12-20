# Round 20261219-gpt-6.1-sol-medium-988af7c-codex0.179.0

`gpt-6.1-sol` at effort medium, 39 challenges, 2 runs of each. Started 2026-12-20T04:20:11Z.

- re:agent solved 75 of 78, Codex 78 of 78.
- Per solve, re:agent costs 3% less than Codex (between 9% less and 4% more over other draws of the challenges).
- Per run, re:agent takes 17% less time than Codex (between 24% less and 10% less over other draws of the challenges).
- re:agent is behind: it solves fewer.
- Made by hand before bench existed and brought in afterwards; its costs are in the ledger of the proxy on port 8787.
- batch-receipts still had its first spec, which did not say what a checkpoint holds.

| | re:agent 988af7c | codex 0.179.0 |
|---|---|---|
| Solved | 75 of 78 | 78 of 78 |
| Cost in all | $6.27 | $6.72 |
| Cost per solve | $0.0837 | $0.0862 |
| Requests per run | 10.4 | 8.1 |
| Time per run, mean | 98 s | 118 s |
| Time per run, median | 61 s | 87 s |
| Input tokens per run | 136,901 | 132,174 |
| of them cached | 122,929 | 117,166 |
| Output tokens per run | 4,020 | 4,444 |

re:agent is cheaper on 23 and faster on 33 of the 39 challenges both ran.

## Not solved

- `lab-batch-receipts-reagent-a37407ff` (agent exit 0): FAILED (failures=1)
- `lab-batch-receipts-reagent-e2d21135` (agent exit 0): FAILED (failures=1)
- `lab-schedule-window-reagent-fa9b9c58` (agent exit 1): FAILED (failures=3)

## By challenge

Mean of each side's runs; dearest for Codex first.

| Challenge | re:agent solved | cost | time | Codex solved | cost | time |
|---|---|---|---|---|---|---|
| atlas-build | 2 of 2 | $0.319 | 451 s | 2 of 2 | $0.280 | 372 s |
| board-regressions | 2 of 2 | $0.225 | 226 s | 2 of 2 | $0.230 | 272 s |
| billing-hotfixes | 2 of 2 | $0.175 | 171 s | 2 of 2 | $0.209 | 234 s |
| batch-receipts | 0 of 2 | $0.159 | 213 s | 2 of 2 | $0.188 | 271 s |
| card-stream | 2 of 2 | $0.126 | 152 s | 2 of 2 | $0.171 | 198 s |
| close-reports | 2 of 2 | $0.162 | 187 s | 2 of 2 | $0.164 | 193 s |
| snapshot-repairs | 2 of 2 | $0.110 | 129 s | 2 of 2 | $0.163 | 196 s |
| vendor-formats | 2 of 2 | $0.148 | 160 s | 2 of 2 | $0.148 | 181 s |
| formula-engine | 2 of 2 | $0.125 | 150 s | 2 of 2 | $0.146 | 177 s |
| stock-counts | 2 of 2 | $0.102 | 137 s | 2 of 2 | $0.138 | 190 s |
| catalog-keys | 2 of 2 | $0.153 | 203 s | 2 of 2 | $0.137 | 374 s |
| casebook-queries | 2 of 2 | $0.100 | 127 s | 2 of 2 | $0.122 | 143 s |
| schedule-window | 1 of 2 | $0.080 | 113 s | 2 of 2 | $0.106 | 164 s |
| route-prefix | 2 of 2 | $0.126 | 175 s | 2 of 2 | $0.102 | 148 s |
| command-help | 2 of 2 | $0.078 | 96 s | 2 of 2 | $0.085 | 114 s |
| schema-matrix | 2 of 2 | $0.102 | 132 s | 2 of 2 | $0.074 | 105 s |
| dispatch-limit | 2 of 2 | $0.056 | 66 s | 2 of 2 | $0.069 | 90 s |
| parcel-zones | 2 of 2 | $0.066 | 89 s | 2 of 2 | $0.065 | 103 s |
| mail-catalog | 2 of 2 | $0.081 | 110 s | 2 of 2 | $0.064 | 95 s |
| archive-preview | 2 of 2 | $0.038 | 50 s | 2 of 2 | $0.059 | 91 s |
| audit-envelopes | 2 of 2 | $0.068 | 88 s | 2 of 2 | $0.057 | 79 s |
| region-rules | 2 of 2 | $0.047 | 58 s | 2 of 2 | $0.056 | 59 s |
| rate-bands | 2 of 2 | $0.050 | 45 s | 2 of 2 | $0.052 | 44 s |
| render-plugins | 2 of 2 | $0.048 | 56 s | 2 of 2 | $0.046 | 65 s |
| stop-calendar | 2 of 2 | $0.045 | 48 s | 2 of 2 | $0.043 | 60 s |
| journal-cursor | 2 of 2 | $0.028 | 35 s | 2 of 2 | $0.041 | 65 s |
| sku-remap | 2 of 2 | $0.045 | 32 s | 2 of 2 | $0.041 | 43 s |
| event-expiry | 2 of 2 | $0.030 | 34 s | 2 of 2 | $0.038 | 54 s |
| label-index | 2 of 2 | $0.029 | 24 s | 2 of 2 | $0.037 | 38 s |
| cache-alias | 2 of 2 | $0.026 | 30 s | 2 of 2 | $0.033 | 44 s |
| ledger-rollup | 2 of 2 | $0.021 | 30 s | 2 of 2 | $0.033 | 52 s |
| table-export | 2 of 2 | $0.031 | 43 s | 2 of 2 | $0.032 | 56 s |
| batch-convert | 2 of 2 | $0.032 | 31 s | 2 of 2 | $0.029 | 45 s |
| rust-rescale | 2 of 2 | $0.018 | 25 s | 2 of 2 | $0.026 | 36 s |
| invoice-drift | 2 of 2 | $0.026 | 35 s | 2 of 2 | $0.024 | 43 s |
| note-indent | 2 of 2 | $0.015 | 17 s | 2 of 2 | $0.016 | 33 s |
| page-origin | 2 of 2 | $0.015 | 18 s | 2 of 2 | $0.014 | 27 s |
| promo-range | 2 of 2 | $0.016 | 16 s | 2 of 2 | $0.014 | 28 s |
| node-duration | 2 of 2 | $0.015 | 14 s | 2 of 2 | $0.011 | 25 s |
