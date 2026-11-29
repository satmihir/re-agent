# Auto routing

Auto is **off by default**. A TypeSafe key by itself does not enable it or make
routing calls. With provider credentials and `TYPESAFE_API_KEY` exported in your
shell (the CLI does not automatically load `.env`):

```sh
./reagent chat --auto
./reagent run --auto --workspace ./repo "Fix the bug and run the tests."
```

Without an explicit provider/model or `REAGENT_MODEL`, `--auto` starts with
`gpt-6.1-sol / medium` as fallback. An explicit effort still wins. Otherwise the
configured model/effort is the fallback; Auto requires a supported catalog pair
with a known window. Auto offers **`gpt-6-luna` and `gpt-6.1-sol` at low, medium
and high effort** when supported and usable with the process's OpenAI
credentials or proxy:
six default pairs, selected in one joint Jev decision. Low targets clear mechanical
work, medium bounded multi-step reasoning, and high difficult diagnosis and subtle
invariants. These are routing heuristics, not measured capability rankings;
Luna/high is not assumed to outrank Sol/low. The configured fallback is retained
and deduplicated; a different configured model also contributes its high pair
when supported (at most eight pairs). A sole candidate or missing TypeSafe key
needs no router calls.
Normal run/chat defaults are **`gpt-6.1-sol` at high effort**; explicit model,
`REAGENT_MODEL` and effort selections still win. Selecting 6.1 Sol in the picker
also defaults to high. Opt-in Auto keeps its separate fallback described above.
The `/model` picker lists every catalog model with its number, efforts and
context window; a model outside the catalog can still be named with `--model`.

In chat, `/auto` reports state, `/auto on` enables routing with the current
manual pair as fallback, and `/auto off` pins the current model/effort. Successful
explicit `/model` or `/effort` selection also exits Auto; rejection or picker
cancellation does not. `/reset` retains the Auto setting but starts fresh accounting.

Auto sends routing data to `https://api.typesafe.ai/v1/systemone`; `/auto on`
shows this disclosure in chat. `--auto` does not add a startup banner. This is
what leaves the machine: TypeSafe receives the full effective root `AGENTS.md`,
every summary and the latest user request in full, earlier user requests, the
latest complete plan, and selected recent assistant/tool/shell evidence with
provenance. Noncritical text may be shortened to 512-byte previews; evidence includes file contents and
command output. Those contents can contain secrets beyond withheld file names.
Transport credentials remain in the HTTP header, and native reasoning is
omitted; there is no general secret filtering of content you or tools supplied.
The packet has deterministic bounds and explicit omission/preview markers. When
a long session would not otherwise fit, earlier user requests yield oldest first,
to 512-byte previews and then to a counted omission. The rest of the critical
material is never truncated: if it does not fit, Auto uses compatible fallback
without contacting Jev.
The selected generative model receives full admitted history, not this packet.

Jev `jev-1.13.0` chooses a joint model/effort route at turn start, after every
three generations, or on new non-permission tool failure evidence, always after
complete tool batches. **Model changes are allowed only at user-turn start.**
Within a run, only the current model's effort pairs are eligible, even on tool
failure. Jev is asked for the cheapest allowed pair that can do the next
segment well. Admitted pairs form a cost ladder: Luna, then Sol, then any other
configured model, with each model's efforts in catalog order. This is not a
capability ranking. Auto selects the first pair whose cumulative Jev
probability reaches 0.80 (a heuristic, not a calibrated quality claim); confidence
is recorded but does not gate selection. Fallback applies only without a valid
decision: the configured pair at turn start, the current pair mid-run. Fewer
than two eligible routes means no Jev call. Tool failure prompts reconsideration,
not automatic high effort; a failure-driven selection of a higher pair bypasses
dwell. Other switches dwell for three generations. At most three route changes
occur per run, after which routing stops and the task continues on its current
route. A router error disables further router attempts for that run; the next
user turn can try again. Cancellation stops instead of falling back and generating.

Full destination requests are validated before changes. Incompatible or overfull
fallback is deferred without discarding evidence. Model changes use the
[`/model` handoff](reagent-usage.md#in-chat), changing the prefix and potentially requiring a full uncached
prefill on the destination. Returning to a model rebuilds the projection, not
its old native branch. Effort-only changes retain native state but do not
guarantee cache hits. No new session, trace, budget or authority is created,
and completed tools are never replayed. There
is no automatic mid-run compaction or generative-error retry. Existing between-
turn compaction remains a separate capacity action.

The router bounds the complete request to 32 KiB, successful responses to 16 KiB,
and each operation to two seconds; redirects and automatic retries are refused.
It validates version, choice, confidence, distribution and reported token usage.
`auto.route` trace events record decisions, packet size/hash/omission markers,
latency and switch/fallback/defer reasons, not another copy of packet contents.
A follow-up `auto.route` event records the first post-switch generation attempt's
input and cached-input tokens (or unknown usage), linked by switch step.
Results and `/status` show Jev usage separately from generation tokens; unknown
costs stay unknown. Preview and scripted replay reject `--auto` before any live
request. Net latency, cost and semantic quality need an end-to-end comparison;
the earlier six synthetic Jev requests established only API conformance.

`.env` is not loaded by ordinary CLI startup; supply `TYPESAFE_API_KEY` through
the environment without pasting it into a prompt or command argument. Reported
routing latency and token usage do not establish downstream quality or
end-to-end speedup.
