# Using re:agent

The commands, flags and settings of the `reagent` binary. For how the code
works, see [the overview](reagent-overview.md). Related pages:
[signing in with ChatGPT](reagent-chatgpt-sign-in.md),
[tools and trust](reagent-tools-and-trust.md),
[Auto routing](reagent-auto-routing.md) and
[friction reports](reagent-friction.md).

## Running it

`./reagent chat --resume ID` continues a chat by the session ID its welcome
shows. Resume needs the provider credential again. It restores recorded
context but does **not** restart an interrupted model request or tool; an
in-flight tool may have unknown effects. Recovery explains uncertainty on
stderr and waits for a new message. It starts in the original launch
workspace; other workspace approvals must be granted again. Only live chats
have resumable IDs (not `--scripted`), and `/reset` or `/model NAME fresh`
shows a new ID while preserving the old checkpoint. There is no automatic
crash recovery. Resume accepts `--recap`, `--trace-dir` and `--openai-auth`,
but not flags that replace saved settings.

For an unattended task, `./reagent run --workspace ./your-repo --model-retry-window 12h "Your task"` keeps its current model request alive through temporary network errors, 429/5xx replies, and explicitly coded proxy overloads. It waits with backoff, reports retries on stderr and in the trace, and stops scheduling retries after the 12-hour window; a request already in flight may still complete. A failed attempt without reported usage is counted separately, so displayed token totals may be lower than the bill. The default (`0`) retains the short existing HTTP retry policy. It never retries a tool call: a lost model response may nevertheless have been generated and billed again on retry. This does not recover from the process exiting, machine sleep, an interrupted tool, or a permanent provider error. The flag also works with live chat and survives `chat --resume`, but resume itself does not restart an interrupted request.

A `claude-` model name selects Anthropic and a `gemini-` name Gemini;
`--provider` makes it explicit. Each submitted prompt in `run` or `chat`
includes a dated workspace snapshot:
local date and time zone, and, when available, Git branch, upstream, divergence
from `origin/main` (or `origin/HEAD`), last fetch, and change counts. It is a
local observation; re:agent never fetches automatically. The preview includes it.

At launch, re:agent also loads the workspace root's `AGENTS.md` into its
instructions, if it is valid UTF-8 and at most 32 KiB. A session's instructions
never change mid-conversation: Anthropic binds thinking blocks to the exact
system prompt, and every provider's cache depends on it. After a
`switch_workspace`, the result names the new root and carries its `AGENTS.md`
(or says to read it if it doesn't fit); the instructions pick up the new root
only when no earlier model output is sent again, which is after `/reset`,
compaction, or `/model`. Changing the effort leaves the text alone. An invalid or oversized
file is skipped with a warning. Use `--no-project-instructions` on `run` or
`chat` to leave it out, for example when comparing requests. Project text
cannot grant tools beyond the chosen mode.

Context GC is **on by default** for new run/chat sessions. Use
`--context-gc=false` to disable it. Resume preserves the saved setting, including
off in older sessions. GC's age/consolidation experiments remain off by default.

## External MCP configuration

`reagent mcp list` validates and lists named servers from `reagent/mcp.json`
under the user configuration directory: `~/Library/Application Support` on
macOS, or `$XDG_CONFIG_HOME` (default `~/.config`) on Linux. For example:

```json
{"servers":{"notes":{"url":"http://localhost:7331/mcp"},"issues":{"url":"https://issues.example.com/mcp","bearer_env":"ISSUES_MCP_TOKEN"}}}
```

HTTP is allowed only for `localhost`, canonical `127.0.0.0/8` addresses, or
`[::1]`. LAN and internet servers require HTTPS. An HTTPS entry can include an
absolute `ca_file` path or a `bearer_env` variable name (not a token value).
`list` shows each server's endpoint, TLS mode, and auth mode, in alias order.
A missing file yields an empty list. Listing never connects or loads tokens or
CA files.

Add `"description": "Meeting notes, read and append"` to a server's object to
tell the model in your own words what the server is for. It is one line of at
most 200 bytes, shown next to the alias in the `mcp_list` declaration of every
Session that selects the server. Unlike anything the server sends, it is
trusted as your instruction, so do not paste server-supplied text into it.

`reagent mcp inspect notes` connects only to the named endpoint over MCP
2025-11-25 Streamable HTTP and lists its tools. It never invokes them. HTTPS
verifies the server's certificate name and uses system trust unless a `ca_file`
is set, in which case only that file's certificates are trusted. Set any
configured bearer variable before inspecting. Inspection does not follow
redirects or use proxy settings.

Select servers with repeatable `--mcp NAME` on `chat`, `run`, or `serve`, for
example `reagent chat --mcp notes --mcp issues`. Interactive chat shows the exact
endpoint, tool, and arguments before each invocation that needs review. The default is **Deny**;
**Allow once** permits just that call. A served Session needs a registered human
connection to approve calls. `run` and noninteractive chat only list and
describe tools. A described tool can be called again later in the same Session
without describing it again, unless the server has changed its description or
input schema. MCP tools are unavailable in plan mode, child agents, and BTW
questions. `--mcp` cannot be combined with read-only, scripted, or preview
execution. Repeat the selection when resuming; settings and credentials are
loaded anew rather than restored from history.

To authorize repeated reads without a prompt, add `"read_only_tools": ["list_cameras", "get_snapshot"]` to that server's object in `mcp.json` and reopen the Session. Only register tools you trust to be read-only for **all arguments**. This is a standing grant, not a sandbox: the server receives the arguments and can change behavior. Names match exactly, including case. New tools and tools with only a server-provided `readOnlyHint` still need approval. Remove names and reopen to revoke access without review. A consent owner is still required.

An image-enabled host can privately cache previews and send them to the model provider, including in later turns. Leave `get_snapshot` out if you want to review each capture.

A host that embeds re:agent can define servers itself with
`SessionOptions.mcp_host_servers` (or `resume_session_with_host_mcp`), without
`mcp.json`. `tools` limits what the model can discover and call. `token` is a
function that returns a current bearer token, for credentials that expire: it is
called before each discovery and each call, and is told when the server refused
the last token with HTTP 401. If it returns an error, the model sees that text
and nothing is sent. re:agent never signs in or stores a token itself.

An MCP call can send conversation or workspace data and change external state.
Review the full arguments before approving. Server results are untrusted and may
be sent to the model provider or retained in history and traces. If the Run
reports unknown effects, check the external system before trying again;
re:agent does not retry or replay the call.

## In chat

| | |
|---|---|
| `/plan`, `/plan <text>` | Toggle plan mode, or start planning with a message. The model may read but cannot edit or run commands until you turn it off. |
| `/model`, `/effort` | Pick a model or reasoning effort with the arrow keys; successful selection pins manual mode. |
| `/fast [on\|off]` | Toggle faster service at higher token rates, on the models that support it. |
| `/auto [on\|off]` | Report, enable or disable optional TypeSafe routing. |
| `!command` | Run a shell command yourself; its output joins the conversation. |
| `/context` | What the next request is made of, including project instructions and past workspace snapshots, byte by byte. |
| `/compact [-v] [what to keep]` | Ask the current model for a handoff summary and replace the conversation with it. `-v` prints the summary; extra text gives the model a focus. Works in plan mode or when blocked, but not with `--scripted`. |
| `/friction` | Ask the model to review rough edges in the harness. An ordinary turn, with or without `--report-friction`; run it at the end. |
| `/review [low\|medium\|high\|max]` | Review the current branch against its default branch, plus uncommitted files. An ordinary turn; above `low` it uses parallel read-only agents. |
| `/skills` | List the skills found in your home and workspace skill folders. `/NAME [arguments]` runs one. |
| `/diff` | The full diff of what the file tools changed in the last turn. |
| `/status`, `/trace` | Model, workspace, token totals, and the last run's trace. |
| `/edit` | Write the next message in `$VISUAL` or `$EDITOR`. |
| `/reset`, `/help`, `/exit` | Start over, list these commands, or leave. |

`/model <number or name>` carries the conversation
as one deterministic, JSON-escaped historical text block, with **no summary
request and no network call during the switch**. It includes recorded user and
assistant text, constraints, workspace/plan markers, tool arguments and exact
outcomes, shell records, and any existing summaries. Original history stays in
the session; new responses continue natively. Repeated switches rebuild from
the original records, not nested handoffs. Provider-native state, including
opaque reasoning, is retained locally but omitted from the handoff: this is
not lossless native continuation and may change answer quality or cache costs.
Tool and shell records are individually labelled `untrusted_tool_data`, including
file contents and command output. They still travel inside user-role text:
labels and JSON escaping are not a structural trust boundary or a guarantee
against embedded instructions gaining influence.

Normal switches keep session identity, permissions, workspace grants, blocking,
seen-call IDs, and token totals; effort resets to the destination default.
A failed or cancelled switch keeps the old model and usable state, never an
empty fallback. Unresolved tool batches and uncertain effects refuse a handoff.
`/model <number or name> fresh` explicitly discards the conversation and starts
a new session; selecting the current model is still a no-op, even with `fresh`.

Carried history must fit the destination encoding and its known catalog window.
Admission uses the latest successful generation's reported input tokens divided
by encoded body bytes **excluding native reasoning/thinking items**, which the
handoff omits. The numerator still includes all reported input tokens, so large
reasoning blobs cannot dilute the text rate. It applies a 1.5× margin and a
0.25-token/byte minimum. Without a measurement, or across providers, it uses
0.5 tokens per byte. All estimates add
16,000 tokens of output headroom; they are not exact token counts or an OpenAI
output cap. Different content/model tokenizers can invalidate the estimate;
the provider remains authoritative. Unknown windows refuse a nonempty handoff.
There is no truncation or automatic summary request: if it cannot fit, the
switch offers `/compact` then retry `/model`, or `fresh` to discard explicitly.
The next user message and later growth can still exceed limits. `/context` measures
the outgoing view; `/trace` shows switch validation metadata until the next run.

Writing `/plan` in a chat sentence also starts plan mode and keeps `/plan` in
the sent message. Like other chat messages, surrounding whitespace is trimmed.
On a styled terminal, the plan prompt and sent-message prefix are teal.

When a planning reply contains a complete `<plan>` block, an interactive picker
can implement it in this conversation, start fresh with only that plan, or keep
planning. Only arrow keys and Enter can choose a handoff; typing a reply closes
this picker without implementing anything. Without a terminal, `/plan` and an
implementation request do the handoff.

Ctrl-C cancels a running turn without ending the chat. If a model request
fails, for example on a provider overload, the conversation is kept and your
next message picks up where it stopped.

## Configuration

| Flag | Meaning |
|---|---|
| `--workspace` | Initial directory the tools may see. Defaults to the current one. |
| `--allow-workspace PATH` | Preapprove an exact absolute workspace or prospective destination; repeatable. Approved roots can be used per tool call through `workspace`. Grants are not saved, so pass the flag again with `--resume` or `--continue` to re-grant. |
| `--model`, `--provider` | Model to use. Falls back to `REAGENT_MODEL`, then the provider's default (`gpt-6.2-sol` for OpenAI without `--auto`). |
| `--reasoning-effort` | Effort from the model's own vocabulary; `auto` uses the catalog default (`high` for Sol 6.2). |
| `--auto` | Opt in to Jev routing; off by default. With no explicit target, fallback is `gpt-6.1-sol` at medium effort. |
| `--agents` | Concurrent agents are on by default for `run` and `chat`; disable with `--agents=false`. Scripted replay keeps them off and rejects explicit `--agents`. |
| `--openai-auth auto\|key\|chatgpt` | Which OpenAI credential to use. Defaults to `REAGENT_OPENAI_AUTH`, then `auto`. |
| `--continue`, `--resume [ID]` | Reopen this workspace's latest chat, or pick a saved one (or name it by ID). |
| `--web-search` | Let the model use the provider's hosted web search; off by default. |
| `--model-retry-window DURATION` | Keep retrying temporary model failures for this long, for example `12h`; `0` (the default) disables it. |
| `--context-gc` | Stop resending superseded tool results, with `recall` to fetch one back. On by default; disable with `--context-gc=false`. |
| `--agent-questions` | Let a child agent pause to ask its parent a question; off by default. |
| `--read-only` | Withhold writing and execution. |
| `--plan` | Start `run` or `chat` in plan mode; the model may only use read tools. |
| `--no-project-instructions` | Do not load the workspace root's `AGENTS.md`. |
| `--report-friction` | Opt in to trace-only harness reports on `run` or `chat`; off by default. |
| `--git-do recipe\|off` | `git_do` carries out a routine git outcome with a fixed recipe and returns proof. Defaults to `recipe`: the model names the recipe, with no router key needed. `off` disables the tool. |
| `--max-steps`, `--max-tool-calls` | Optional budgets per run or chat turn. Both default to `0` (unlimited); positive values set limits. |
| `--in-run-compact` | Bounded summaries inside a long run are on by default for new `run` and `chat` sessions; disable with `--in-run-compact=false`. Resume preserves the saved setting. The 40% trigger uses a conservative 1.5× estimate, so it may fire at roughly 27% of measured usage. If skipped, ordinary requests proceed without a new limit. Unknown windows and an overflowing first request cannot be rescued. |
| `--scripted FILE` | Replay recorded model responses instead of calling a provider. |

The retired `--git-do jev` mode is rejected. Omit the flag or use
`--git-do recipe` to keep `git_do` enabled. This does not change Jev model
routing through `--auto`.

To route OpenAI requests through a proxy that speaks the Responses API, set
`API_PROXY_URL` to its full endpoint and `API_PROXY_PROVIDER=openai`. For a
proxy that speaks the Anthropic Messages API, set `API_PROXY_PROVIDER=anthropic`
and `API_PROXY_URL` to its full endpoint, such as
`http://127.0.0.1:8080/run/1/v1/messages`. Exit
codes are 0 for a completed run, 1 for one that did not complete, and 2 for a
bad invocation.

## Every run is on disk

Each run writes an append-only JSONL trace with the exact bytes of every
request and response, alongside what the harness made of them. It is saved
under `~/Library/Caches/reagent/runs/` on macOS and `~/.cache/reagent/runs/`
on Linux. `jq` is the viewer:

```bash
# What the model was given at step two.
jq 'select(.type=="model.requested" and .step==2) | .data' events.jsonl

# What each tool returned.
jq -c 'select(.type=="tool.finished") | {name: .data.name, outcome: .data.outcome.code}' events.jsonl
```

Traces hold file contents and command output, so treat them like the
workspace they came from. Every ordinary run records the build revision used
by `reagent version`; unavailable build metadata is shown as `unknown` by readers.

## Endpoints and transport timeouts

Trusted gateways and offline fake servers can override these base URLs:

| Variable | Default | Appended route |
| --- | --- | --- |
| `REAGENT_OPENAI_BASE_URL` | `https://api.openai.com/v1` | `/responses`, `/models` |
| `REAGENT_ANTHROPIC_BASE_URL` | `https://api.anthropic.com/v1` | `/messages` |
| `REAGENT_JEV_BASE_URL` | `https://api.typesafe.ai/v1` | `/systemone` |
| `REAGENT_OPENAI_AUTH_ISSUER` | `https://auth.openai.com` | OAuth routes |

Include the API prefix (normally `/v1`) in inference base URLs. Empty/unset
values keep the defaults; trailing slashes are removed. Values must be full
HTTP(S) URLs with a host and no query or fragment. Invalid values fail at startup without echoing the
URL; displayed/traced endpoint passwords are masked. Treat overrides as trusted
destinations: they receive their provider's credentials. Redirects are not
followed.

Anthropic accepts one of two credentials. `ANTHROPIC_API_KEY` is sent as
`x-api-key`; `ANTHROPIC_AUTH_TOKEN` is sent as `Authorization: Bearer` for
gateways that expect a bearer token. Each request carries exactly one of the
two headers, and the token is redacted from traces like a key. An empty value
counts as unset. Setting both is an error when a live Anthropic model is
selected (at startup, on a model switch or for an agent); OpenAI, Gemini and
offline (`--scripted`, `--show-context`) runs ignore the pair. Point
`REAGENT_ANTHROPIC_BASE_URL` at the gateway's Messages API prefix, the URL that
`/messages` completes: unlike tools that append `/v1/messages` themselves, it
normally ends in `/v1`. Whether a given gateway accepts re:agent's requests,
including its `anthropic-beta` headers, depends on that gateway; re:agent
does not test any.

For short-lived tokens, a command can print a credential instead. Each
credential variable has a command form named `REAGENT_<VARIABLE>_COMMAND`:
`REAGENT_OPENAI_API_KEY_COMMAND`, `REAGENT_ANTHROPIC_API_KEY_COMMAND`,
`REAGENT_ANTHROPIC_AUTH_TOKEN_COMMAND` and `REAGENT_GEMINI_API_KEY_COMMAND`.
re:agent runs it with `/bin/sh -c` in its own environment, stdin closed and
stderr discarded, on the first model request rather than at startup. The trimmed
stdout is sent exactly as the variable's value would be and is redacted like
it. The result is cached for the process, shared by agents and Sessions. When
the provider answers 401, the command runs once more and the request is sent
once more; a second 401 is an ordinary error. A failure, empty output or
output over 64 KiB stops the request with an error naming the variable and
exit status, never the output. `REAGENT_KEY_COMMAND_TIMEOUT` bounds each run:
whole seconds from **1 to 3600**, default **30**; cancelling the Run stops the
command too. A command and its variable (or, for Anthropic, any two of the four
sources) conflict in the same way as the key and token above, and offline runs
never start the command. Gemini still sends its credential as
`x-goog-api-key`, so a Gemini command suits only a gateway that rotates that
value; Vertex AI is not supported. Tool and shell commands never see these
variables or their output.

Gateways often name catalog models differently, such as `openai/gpt-6.1-sol`.
`REAGENT_OPENAI_MODEL_PREFIX` and `REAGENT_ANTHROPIC_MODEL_PREFIX` are put
before the catalog id in the `model` field of requests to that provider's base
URL, including OpenAI image generation. Nothing else changes: model selection,
efforts, prices, prompt-cache keys, saved Sessions and the run's configured
model keep the catalog id, and a response that echoes the prefixed name is
recorded under the catalog id. Request bodies in traces show the name actually
sent. ChatGPT plan and `API_PROXY_URL` requests do not use the base URL, so they
never get a prefix; Gemini has none. Empty values mean no prefix.

`API_PROXY_URL` is a **full endpoint**, not a base URL, for the one provider
named by `API_PROXY_PROVIDER` (`openai` or `anthropic`). It takes precedence
over that provider's base URL, uses streaming, and receives no provider
credential: the proxy supplies its own, so no key needs to be set, and one that
is set (a dummy is fine) is not sent. Other providers, Jev and OAuth keep their
own endpoints and credentials; ChatGPT auth cannot be combined with an OpenAI
proxy. A proxied Anthropic run never asks `/models` for an unlisted model's
output limit.

`REAGENT_RESPONSE_HEADER_TIMEOUT` and `REAGENT_RESPONSE_IDLE_TIMEOUT` accept
whole integer seconds from **1 to 3600**, defaulting to **600** and **300**.
Duration strings such as `5m`, fractions and out-of-range values fail at startup.
The settings apply to all harness HTTP clients, including authentication;
authentication's existing overall deadlines still apply.

`REAGENT_WORKSPACE_GIT_TIMEOUT` bounds each Git probe in the workspace snapshot
attached to a turn: whole seconds from **1 to 3600**, default **2**. A probe that
runs out of time leaves the Git section out of that snapshot. Raise it on a
heavily loaded machine so the snapshot doesn't depend on how busy the machine
is.
