# re:agent versus Codex

Runs a given re:agent and a given Codex on the same challenges with the same OpenAI model and effort,
and says how they compare: solves, cost and time. It is how we check that re:agent stays competitive.

```sh
export BENCH_HOST=user@machine
bench/versus/benchctl round --reagent HEAD --codex 0.179.0 --model gpt-6.1-sol --cap 15
bench/versus/benchctl status
bench/versus/benchctl report NAME
bench/versus/benchctl history
```

`round` spends money, up to `--cap` dollars; nothing else does. A full round of the 39 challenges,
twice each with both agents, costs about $13 on `gpt-6.1-sol` at medium and takes about an hour.

## What a round does

1. `benchctl`, in a checkout, turns `--reagent` into a commit, sends that commit's `rust/` to the
   bench machine and copies the bench, the lab and the challenges there. `--reagent` takes a commit,
   branch, tag, `HEAD` or `pr/N`. Only committed source is sent.
2. `bench`, on the bench machine, builds that re:agent as a static binary, and fetches that Codex
   from npm with the model list of the same release, unless they are there already.
3. It starts a metered proxy for the round alone: pinned to the model and effort, capped at `--cap`,
   with its own ledger. The agents hold no credential; the proxy does.
4. Smoke: one small challenge with each agent. If either cannot reach the model or does not solve it,
   the round ends there, a few cents in.
5. Every challenge in `suite.txt`, `--repeat` times (2). Both agents work on a challenge at the same
   time, four challenges at once (`--jobs`), each agent in its own container with no network but the
   proxy. The hidden tests grade the change each leaves.
6. It writes `report.md` and `summary.json` in the round's folder and stops the proxy.

A round that stopped (the cap, `benchctl stop NAME`, a reboot) goes on with
`benchctl resume NAME --cap DOLLARS`, where the cap is the round's new total; runs already made are
kept. A run the proxy refused for the cap is not counted and is made again.

If the machine loses its network, requests cannot reach the model at all. Such a run is not counted
either: the round waits up to 30 minutes for the network, makes the run again, and stops if the
network stays away. An error the provider answers with is different; that one is the agent's to
handle, and the run counts.

## Reading the report

- **Cost per solve** is all the side spent over the runs it solved, at the prices in `prices.json`.
- **"Between X and Y over other draws of the challenges"** is the 5th to 95th percentile of the ratio
  when the challenges are resampled. If the range spans both "less" and "more", this round does not
  establish the difference.
- **Not solved** lists each failed run with the last telling line of the hidden tests.
  `benchctl show NAME RUN_ID` gives a run turn by turn, `benchctl diff NAME CHALLENGE` sets the two
  agents side by side, and the raw transcripts are on the machine in `rounds/NAME/raw/RUN_ID/`.
- `benchctl report NAME --codex-from OTHER` sets a round's re:agent against the Codex runs of another
  round of the same model and effort. That halves the cost of trying a change to re:agent
  (`round --only reagent`), and the report says the two sides were not measured together.
- `benchctl pull NAME` copies the report and totals into `rounds/NAME/` here and lists the round in
  `rounds/README.md`, the dated record of every comparison.

## Another model

Any OpenAI model that the pinned Codex lists and re:agent's catalog has:

1. Add its prices to `prices.json`, in dollars per million tokens. The proxy will not start without.
2. `benchctl round ... --model MODEL --effort EFFORT`. `benchctl agents` shows which models each
   Codex on the machine lists.

Figures of different models or efforts are not comparable; `history` shows the model of each round.

## Challenges

`challenges/CATEGORY/ID/` holds `challenge.toml` (the base image, the test command, a time limit),
`prompt.md` (what both agents are asked), `repo/` (what they start from), `hidden/` (tests laid over
their change to grade it) and `solution.patch` (a change that passes). `suite.txt` lists the ids a
round runs; `py-word-count` is the smoke and not among them.

To add one, copy a challenge, change it, add its id to `suite.txt`, then `benchctl deploy`,
`benchctl lint` and `benchctl check ID`: the hidden tests must fail on `repo/` and pass with the
solution. A round records a hash of its challenges and refuses to go on if they changed under it, so
rounds before and after a change to the suite are told apart by `suite_sha` in their totals.

The hidden tests and solutions are in this public repository. A model trained on it could know them.

## What is where

| Here | What |
|---|---|
| `benchctl` | The checkout's side: resolve, send, start, ask |
| `bench` | The machine's side: builds, the proxy, the rounds, the report |
| `lab/` | One agent on one challenge: the containers, grading, and reading each agent's transcript |
| `challenges/`, `suite.txt` | The challenges and which of them a round runs |
| `prices.json` | Model prices |
| `rounds/` | Reports pulled back from the machine |
| `versus_test.py` | Offline tests: `python3 bench/versus/versus_test.py` |

On the machine everything is in `~/versus-bench` (`BENCH_DIR`): `agents/` (builds), `src/` (re:agent
sources), `cache/` (the cargo target), `rounds/NAME/` (results, raw transcripts, ledger, logs).
`machine.toml` there can change the defaults at the top of `bench`.

## What the bench machine needs

- Linux with Docker, the images `harness-lab/{python,node,rust}:1` (`lab/images/build`), Rust 1.99.1
  with the target `x86_64-unknown-linux-musl`, and npm.
- A metered proxy at `~/versus-bench/bin/swarm`, started as
  `swarm proxy --config proxy.toml --listen HOST:PORT --ledger DIR`. It holds the model credential,
  refuses a request for another model or effort or past the cap, counts tokens and dollars per run
  under `/run/ID/` and serves them at `/run/ID/usage` and `/usage`. Ours is the proxy of the crucible
  swarm harness. `lab/stub_model.py` is a free stand-in model: with `base_url` and `api_key_env` in
  `machine.toml` the proxy talks to it, and a round runs end to end at no cost.

## Limits

- Two runs per challenge is few. A challenge that one side solves half the time (`batch-receipts`
  and its line-ending test) moves the solve count by luck; read the range, not one round.
- The challenges were written by our own swarm, to tell harnesses apart. They are not a public
  benchmark.
- Times depend on what else the machine does. `bench` refuses a second round at once, but knows
  nothing of other work there.
- Codex runs without sub-agents and without its own sandbox (the container is one), re:agent solo;
  neither reads an AGENTS.md.
- `bench/run.py --agent codex` compares the two on SWE-bench Verified tasks instead; it shares
  nothing with this folder.
