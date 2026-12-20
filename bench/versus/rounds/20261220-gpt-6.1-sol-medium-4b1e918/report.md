# Round 20261220-gpt-6.1-sol-medium-4b1e918

`gpt-6.1-sol` at effort medium, 39 challenges, 2 runs of each. Started 2026-12-20T18:57:46Z.

- re:agent solved 78 of 78, Codex 78 of 78.
- Per solve, re:agent costs 9% less than Codex (between 13% less and 6% less over other draws of the challenges).
- Per run, re:agent takes 18% less time than Codex (between 24% less and 12% less over other draws of the challenges).
- re:agent is level or ahead on solves, cost and time.
- Codex's runs are those of round 20261219-gpt-6.1-sol-medium-988af7c-codex0.179.0, not made beside the others.
- The two rounds did not have the same challenge files.
- Made by hand before bench existed and brought in afterwards; its costs are in the ledger of the proxy on port 8787.
- Only re:agent ran; batch-receipts had the fixed spec.

| | re:agent 4b1e918 | codex 0.179.0 |
|---|---|---|
| Solved | 78 of 78 | 78 of 78 |
| Cost in all | $6.09 | $6.72 |
| Cost per solve | $0.0780 | $0.0862 |
| Requests per run | 10.4 | 8.1 |
| Time per run, mean | 97 s | 118 s |
| Time per run, median | 73 s | 87 s |
| Input tokens per run | 136,230 | 132,174 |
| of them cached | 123,129 | 117,166 |
| Output tokens per run | 3,952 | 4,444 |

re:agent is cheaper on 28 and faster on 34 of the 39 challenges both ran.

## By challenge

Mean of each side's runs; dearest for Codex first.

| Challenge | re:agent solved | cost | time | Codex solved | cost | time |
|---|---|---|---|---|---|---|
| atlas-build | 2 of 2 | $0.267 | 359 s | 2 of 2 | $0.280 | 372 s |
| board-regressions | 2 of 2 | $0.217 | 233 s | 2 of 2 | $0.230 | 272 s |
| billing-hotfixes | 2 of 2 | $0.189 | 201 s | 2 of 2 | $0.209 | 234 s |
| batch-receipts | 2 of 2 | $0.184 | 250 s | 2 of 2 | $0.188 | 271 s |
| card-stream | 2 of 2 | $0.121 | 154 s | 2 of 2 | $0.171 | 198 s |
| close-reports | 2 of 2 | $0.142 | 171 s | 2 of 2 | $0.164 | 193 s |
| snapshot-repairs | 2 of 2 | $0.140 | 151 s | 2 of 2 | $0.163 | 196 s |
| vendor-formats | 2 of 2 | $0.146 | 156 s | 2 of 2 | $0.148 | 181 s |
| formula-engine | 2 of 2 | $0.115 | 149 s | 2 of 2 | $0.146 | 177 s |
| stock-counts | 2 of 2 | $0.105 | 142 s | 2 of 2 | $0.138 | 190 s |
| catalog-keys | 2 of 2 | $0.118 | 155 s | 2 of 2 | $0.137 | 374 s |
| casebook-queries | 2 of 2 | $0.105 | 134 s | 2 of 2 | $0.122 | 143 s |
| schedule-window | 2 of 2 | $0.101 | 149 s | 2 of 2 | $0.106 | 164 s |
| route-prefix | 2 of 2 | $0.124 | 174 s | 2 of 2 | $0.102 | 148 s |
| command-help | 2 of 2 | $0.075 | 93 s | 2 of 2 | $0.085 | 114 s |
| schema-matrix | 2 of 2 | $0.089 | 123 s | 2 of 2 | $0.074 | 105 s |
| dispatch-limit | 2 of 2 | $0.054 | 73 s | 2 of 2 | $0.069 | 90 s |
| parcel-zones | 2 of 2 | $0.062 | 88 s | 2 of 2 | $0.065 | 103 s |
| mail-catalog | 2 of 2 | $0.076 | 102 s | 2 of 2 | $0.064 | 95 s |
| archive-preview | 2 of 2 | $0.036 | 54 s | 2 of 2 | $0.059 | 91 s |
| audit-envelopes | 2 of 2 | $0.063 | 85 s | 2 of 2 | $0.057 | 79 s |
| region-rules | 2 of 2 | $0.043 | 51 s | 2 of 2 | $0.056 | 59 s |
| rate-bands | 2 of 2 | $0.046 | 46 s | 2 of 2 | $0.052 | 44 s |
| render-plugins | 2 of 2 | $0.048 | 61 s | 2 of 2 | $0.046 | 65 s |
| stop-calendar | 2 of 2 | $0.048 | 53 s | 2 of 2 | $0.043 | 60 s |
| journal-cursor | 2 of 2 | $0.025 | 36 s | 2 of 2 | $0.041 | 65 s |
| sku-remap | 2 of 2 | $0.045 | 34 s | 2 of 2 | $0.041 | 43 s |
| event-expiry | 2 of 2 | $0.030 | 34 s | 2 of 2 | $0.038 | 54 s |
| label-index | 2 of 2 | $0.022 | 25 s | 2 of 2 | $0.037 | 38 s |
| cache-alias | 2 of 2 | $0.022 | 31 s | 2 of 2 | $0.033 | 44 s |
| ledger-rollup | 2 of 2 | $0.021 | 29 s | 2 of 2 | $0.033 | 52 s |
| table-export | 2 of 2 | $0.030 | 43 s | 2 of 2 | $0.032 | 56 s |
| batch-convert | 2 of 2 | $0.024 | 32 s | 2 of 2 | $0.029 | 45 s |
| rust-rescale | 2 of 2 | $0.016 | 23 s | 2 of 2 | $0.026 | 36 s |
| invoice-drift | 2 of 2 | $0.025 | 33 s | 2 of 2 | $0.024 | 43 s |
| note-indent | 2 of 2 | $0.015 | 19 s | 2 of 2 | $0.016 | 33 s |
| page-origin | 2 of 2 | $0.018 | 17 s | 2 of 2 | $0.014 | 27 s |
| promo-range | 2 of 2 | $0.018 | 20 s | 2 of 2 | $0.014 | 28 s |
| node-duration | 2 of 2 | $0.015 | 14 s | 2 of 2 | $0.011 | 25 s |
