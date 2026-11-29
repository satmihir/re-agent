<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.png">
    <img src="assets/logo.png" alt="re:agent" width="320">
  </picture>
</h1>

<p align="center"><b>A coding agent that hides nothing, runs on the model you already pay for, and is largely built by itself.</b></p>

<p align="center">
  <a href="https://github.com/satmihir/re-agent/actions/workflows/ci.yml"><img src="https://github.com/satmihir/re-agent/actions/workflows/ci.yml/badge.svg" alt="Build and tests"></a>
</p>

re:agent works on your code from the terminal. It reads the repository, edits
files, runs commands, and tells you what it did. Bring a ChatGPT plan, or an
OpenAI, Anthropic or Gemini API key. Everything it sends a model and
everything it gets back is saved on your own disk, so when it does something
odd you can see exactly why.

## What you can do with it

- **Work on a repository by talking to it.** `reagent` opens a chat in the
  current folder, and `reagent run "…"` does one task and exits. In plan mode
  it reads and proposes before it may change anything. `/review` reviews your
  branch, and `/diff` shows what the last turn changed.
- **Use the model you already pay for.** Sign in with a ChatGPT plan, or set
  an API key for OpenAI, Anthropic or Gemini. Switch model or reasoning effort
  in the middle of a conversation and the history comes along.
- **Hand work to several agents at once.** It starts agents of its own for
  parts of a task, each read-only unless its part needs to write, and keeps
  named teammates around for follow-ups.
- **Leave it working.** Have it run a long command in the background and keep
  chatting; it picks the result up when the command ends.
  `--model-retry-window 12h` carries an unattended task through provider
  outages. Quit, and `reagent --continue` reopens the conversation later.
- **Stay in one conversation for hours.** It stops resending file reads and
  command output that later work has replaced, and summarizes when the
  context fills. The full record stays on disk either way.
- **Bring your setup.** It reads the `AGENTS.md` at your repository's root and
  the skills in `.agents/skills` and `.claude/skills`, the same files Codex and
  Claude Code use.
- **Show it pictures and let it search.** It looks at images in your
  repository, makes new ones with an OpenAI key, and with `--web-search`
  searches the web and lists the pages it used.
- **See exactly what happened.** Each run is one file holding every request
  and response. `/context` shows what the next request is made of, and
  `--show-context` prints a first request with no key and no network.
- **Build on it.** The Session the terminal uses is also a
  [Rust library API](docs/reagent-session-api.md), and `reagent serve` offers
  it to another program over a Unix socket.
  [Covalent](https://github.com/satmihir/covalent), a voice and chat app you
  host yourself, is built this way: every chat is a re:agent Session, and it
  starts coding sessions you steer by voice.

## Is it for you?

re:agent is for someone at home in a terminal, on macOS or Linux, who wants to
know what their agent is doing and to be able to change it. It is one Rust
crate that talks to providers over plain HTTP, with no SDK or agent framework
underneath, written to be read.

It is one person's project, not a company's product. A few things are rougher
than they will be. For now:

- You build it from source. There is no download to install yet.
- There is no sandbox: commands run as you.
- Gemini models work without image viewing, web search or Auto routing.

## Quick start

You need [rustup](https://rustup.rs) and a way to reach a model: a ChatGPT
plan, or an OpenAI, Anthropic or Gemini API key.

```bash
git clone https://github.com/satmihir/re-agent && cd re-agent
rustup toolchain install 1.99.1
make build
```

Sign in to a ChatGPT plan, or skip this and set `OPENAI_API_KEY`,
`ANTHROPIC_API_KEY` or `GEMINI_API_KEY` instead:

```bash
./reagent login
```

Start a chat in a repository of yours:

```bash
./reagent --workspace ../your-repo
```

That is a working agent. From there:

- One task instead of a conversation:
  `./reagent run --workspace ../your-repo "Find why the timeout test fails and fix it."`
- Come back later: `./reagent --continue` reopens this folder's latest
  conversation, and `./reagent --resume` lets you pick one.
- [In chat](#in-chat) lists the commands, and `./reagent help` the flags.
- [Sign in with ChatGPT](#sign-in-with-chatgpt) covers plans, limits and SSH.

To see what re:agent would send a model, without a key or a network:

```bash
./reagent run --workspace . --show-context "Where is the result budget defined?" | jq .
```

## Before you point it at a repository

- **Commands are not sandboxed.** A command re:agent runs has your files, your
  network and your git credentials. `--read-only` withholds writing and
  commands altogether, and plan mode refuses them until you turn it off.
- **The file tools' limits are checks, not a barrier.** They stay inside the
  workspace and refuse `.git`, `.env` and `.env.*`. A command is not bound by
  any of that.
- **Spending is not capped** unless you set `--max-steps` or
  `--max-tool-calls`. Agents are on by default and spend tokens of their own.
- **Traces hold your code.** They contain file contents and command output,
  in files only you can read. Treat them like the workspace they came from.
- **Two options send data somewhere new, and both are off by default.**
  [Auto routing](#auto-routing) sends parts of the conversation to TypeSafe.
  Web search lets a model that has read your files put them into a query.
- **"Completed" means the model replied,** not that the task was done right.
  Read the diff.

## Largely built by itself

re:agent is developed largely by re:agent, working on its own repository. The
loop is one you can use on yours:

1. A milestone is written as a plan in [`docs/`](docs/).
2. re:agent implements it, runs the checks, and opens the pull request.
3. Another agent reviews it, and the findings are posted as comments.
4. re:agent reads the comments, fixes them, and pushes.
5. A human merges.

Its own traces feed the plans.
[One plan](docs/reagent-usage-fixes-plan.md) came from reading 41 real
sessions for the places the harness got in the model's way.
[Another](docs/reagent-tool-fixes-plan.md) came from the places it worked
around its own tools, such as editing files with Python scripts instead of
`edit_file`.

It began as a Go program. The Rust implementation replaced it after the two
binaries were compared across about 4,100 cases; see
[the parity campaign](docs/reagent-rust-parity.md).

## How it's built

Start at `Session::execute_submission` in
[`rust/src/run_loop.rs`](rust/src/run_loop.rs). It is the whole agent loop in
one function: build the request, get one response, validate it, run the tools
it asked for, append the results, repeat. A few rules shape the rest:

- **The model never runs anything.** It proposes calls; the loop decides what
  executes. An accepted call is never run twice and never retried on its own.
- **Requests are built by a pure function.** There are no clocks or file reads
  inside it. Two requests differ only where the conversation does, which also
  keeps the prompt cache warm.
- **A model's own reasoning goes back to it untouched.** A switch to another
  model carries the visible conversation as text instead.

[docs/reagent-overview.md](docs/reagent-overview.md) describes how the code
works today, and [`AGENTS.md`](AGENTS.md) holds the house rules for any agent
working here, re:agent included.

re:agent is licensed under the [MIT License](LICENSE).

The rest of this page is the reference.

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

## Sign in with ChatGPT

`reagent login` opens OpenAI's approval pages in your browser and prints a
fallback URL. Sign in to ChatGPT, approve the pre-filled **re:agent** app name,
and allow **use your ChatGPT plan**. The local callback page says “Return to
re:agent — you can close this tab.” The terminal shows your email, whether
plan usage is enabled, and the available models. If you decline plan usage,
the login is saved but never used for inference: log in again and allow it,
or use `OPENAI_API_KEY`.

While waiting, Ctrl-C cancels. Over SSH, either forward the displayed callback
port with `ssh -L <port>:127.0.0.1:<port>`, or paste the browser's final
`http://127.0.0.1:<port>/auth/callback?...` address into the terminal, even if
the browser could not load that page. The callback and paste paths use the
same state check; the first valid arrival wins. Stray callbacks return 400;
invalid pasted addresses print a diagnostic and leave the sign-in waiting.
On later logins the saved account is reused; account switching and multiple
profiles are not supported. Logout keeps that registration: sign back in with
the saved account or use `OPENAI_API_KEY`, rather than treating logout as an
account switch.

- `reagent auth status` shows the account, plan permission, token expiry and
  available models, never tokens.
- `reagent logout` revokes the refresh token and clears local tokens, keeping
  the installation and account identity for the next login. If revocation
  cannot be confirmed, disconnect re:agent in ChatGPT settings too.
- Refresh is silent during runs, chats and sub-agents, including across local
  processes. Browser approval does not hold the credential lock or stall
  existing sessions. A started refresh finishes and saves its rotating token
  even when the requesting turn is cancelled, with a separate 30-second bound.
  Credentials live in the user **config** directory as a private (0600),
  atomically written `reagent/chatgpt.json` file, not in the cache.

Without a proxy, the default `auto` mode uses a saved login with plan
permission, on your ChatGPT plan rather than API billing, and uses
`OPENAI_API_KEY` only when there is no usable login. A plan request that fails
does not switch to API-key billing.
`--openai-auth auto|key|chatgpt` (or `REAGENT_OPENAI_AUTH`) selects the mode;
the flag wins over the environment. The existing `API_PROXY_URL` /
`API_PROXY_PROVIDER=openai` path remains keyless: both `auto` and `key` keep
that proxy route, without sending an API key. ChatGPT authentication cannot
be combined with `API_PROXY_URL`. The chat header/status and
`run.started` trace show `key`, `chatgpt` or `proxy` authentication.

**Plus has a five-hour usage limit shared across all apps using the plan;
Pro has no such limit.** Manage usage at
<https://chatgpt.com/settings/usage>. A plan usage-limit error stops the turn
without retrying and leaves the chat resumable; wait for capacity or restart
with `--openai-auth key`. A disconnected or expired connection asks you to
run `reagent login` again. No browser approval is requested during inference.
Only the two documented subscription availability stream errors get default
bounded retries; generic in-stream overloads/rate limits and streams cut off
before their final event still require `--model-retry-window`. A cut-off
stream that is not retried leaves the chat resumable. That opt-in window also retries proven pre-send auth
connection failures (including TLS negotiation and proxy CONNECT failures)
and explicit temporary auth-server responses. An ambiguous
refresh failure after sending is not replayed, even on a later turn: its
rotating token may already have been consumed. Tokens are retained locally,
but the connection is marked as needing `reagent login`.

### Endpoints and transport timeouts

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

`API_PROXY_URL` remains a **full OpenAI endpoint**, not a base URL. Together
with `API_PROXY_PROVIDER=openai`, it takes precedence over the OpenAI base URL,
uses streaming, and receives no provider API key. It does not reroute Anthropic,
Jev or OAuth traffic; ChatGPT auth cannot be combined with it.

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
### Auto routing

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

Context GC is **on by default** for new run/chat sessions. Use
`--context-gc=false` to disable it. Resume preserves the saved setting, including
off in older sessions. GC's age/consolidation experiments remain off by default.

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
fallback is deferred without discarding evidence. Model changes use the software
handoff above, changing the prefix and potentially requiring a full uncached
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

## Tools and trust

You grant tools at launch, and nothing the model says can widen that grant.

| Mode | Tools |
|---|---|
| Default | Reading (`list_files`, `read_file`, `search_text`, `git_inspect`, `view_image`), writing (`edit_file`, `write_file`, `delete_file`, and `generate_image` where it is offered), commands (`exec`, `git_do`), the agent tools, and the workspace tools (`request_workspace_access`, `switch_workspace`) |
| `--read-only` | The same without writing and commands; agents it starts cannot write or run commands either |

The [overview](docs/reagent-overview.md#tools) lists every tool and what turns
it on. Plan mode (`chat --plan`, `run --plan`, or `/plan` in chat) narrows the
launch mode: the harness refuses model calls that write or run commands with
`plan_mode`, even though they remain declared.
`--read-only` remains the ceiling. A user-run `!command` still works in chat;
it is not a model tool call. Turn plan mode off with `/plan` to implement.

- **Edits are guarded.** Every change to an existing file must carry that
  file's current SHA-256 digest, as `read_file` reports it. An edit written
  against a stale view is refused instead of applied to the wrong bytes.
- **Secrets stay out.** File tools refuse `.git`, `.env`, and `.env.*`.
  Commands get an allowlisted environment, so the API key never reaches a
  command, the model, or a trace.
- **Commands are not sandboxed.** `exec` runs as you, with your filesystem and
  network. Use `--read-only` when that is too much.
- **Uncertainty stops the run.** A command that timed out may have changed
  anything, so re:agent says so and stops, rather than guessing.

### Changing workspace during a task

The model can call `switch_workspace` to select an existing directory. For a
location outside the approved scope, interactive chat pauses the turn and asks
for consent with **Allow for this session** or **Deny**, defaulting to Deny.
Only fresh arrow keys and Enter choose; pending type-ahead is discarded before
the picker opens. Escape, Ctrl-C, or Ctrl-D cancel without a grant. The complete escaped canonical destination, existing authority, and
provider/trace disclosure appear before the picker. Approval continues the same
turn; later selections within that approved root need no further consent.

Consent lasts until chat exits, including `/reset`, `/model`, and compaction.
It approves that exact root and permitted descendants, not its parent, siblings,
or every Git worktree. Read-only and plan restrictions stay in force. `/status`
shows the current root and approved locations. There is no permanent grant or
in-session revocation command; exit to discard consent.

For a new worktree, the model first calls `request_workspace_access` with the
exact absolute destination, gets consent, creates it via `exec`, then calls
`switch_workspace`. Access requests neither create nor select a directory. A
missing destination must have an existing immediate parent; a redirected
reservation is refused. Git worktree identity is validated, never treated as
permission. Explicitly approved non-Git directories also work.

For one-shot or piped use, preapprove destinations at launch:

```bash
reagent run --workspace /repos/re-agent \
  --allow-workspace /repos/re-agent-fix "Create a worktree there and fix issue 59."
```

`--allow-workspace` is repeatable and accepts existing or prospective exact
absolute destinations. Without consent or preapproval, an outside selection
returns `permission_required`; prompt lines are never consumed as consent.
Both workspace tools must be the sole tool call in their response.

A successful switch rebinds ordinary tools, command working directories, Git
snapshots, status, and model context, and reloads the new root's `AGENTS.md`
(unless disabled). Earlier observations remain historical for their recorded
root. Relative paths and returned digests are not conflated across worktrees.
Same-root selection is a no-op; changing a shell's own directory never selects
a workspace for subsequent tools. Canonical path checks reject symlink escapes
and withheld aliases but are not race-proof sandboxing. Read pagination and
command-output limits are unchanged. Withheld names are case-insensitive on all
platforms, and automatic Git probes disable repository-configured fsmonitor
commands. A switch in exec mode prints an updated notice naming its root.
When read-only or plan mode is active in a workspace other than the original
launch root, snapshots use ref plumbing only: `git status` could execute clean
filters. Branch/upstream/divergence metadata remains available, but change counts
are absent and explicitly marked `counts: "omitted in read-only/plan mode"`.
This policy applies on switches and later turns, and survives reset/model
changes. Launch-root and unrestricted snapshots retain full status collection;
this is not general Git sandboxing.

This feature changes the benchmark request baseline even without a switch:
workspace tools are always declared, general instructions gain workspace-history
guidance, and snapshots, shell records, and model-facing tool outcomes carry
workspace attribution. The handoff prompt also includes workspace guidance.
Per-result attribution is intentionally retained before the first switch for
unambiguous history and trace replay; it counts toward the existing result limit.
See the 2026-09-30 request-compatibility note in `docs/archive/reagent-v0-design-2026-10-02.md` §6.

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

### Reporting harness friction

For sessions testing re:agent itself, opt in at launch:

```bash
reagent chat --workspace . --report-friction
# At the end of the conversation, enter /friction.
python3 bench/friction.py --since 2026-09-30
python3 bench/friction.py --json --since 2026-09-30 /path/to/extra-traces
```

The flag works on `run` too. It adds `report_friction`, a read-class tool
available in read-only and plan modes, and instructions to report harness rough
edges briefly while continuing the task. It changes requests: **never enable
it in benchmark runs**. Without it, ordinary requests are unchanged.

Reports are recorded in traces, not in a separate local log; the opt-in exporter
below can copy derived records to S3. Ten validated reports are
allowed per process, including across `/reset`, `/model`, and compaction;
invalid submissions do not consume the cap. A report has a category, a nonblank
one-line summary of up to 300 Unicode characters, optional details of up to
4,000 characters, and up to 20 related call IDs. IDs need not exist. Activity
shows only category and summary; reports have no operation recap.

`/friction` takes no arguments and works without the flag, independently of the
cap. It spends an ordinary turn, keeps its reply in history, and follows normal
blocking, cancellation, and automatic compaction. It reviews only the history
still available to the model, including summaries; it does not reload old traces.

The Python reader searches the normal cache plus supplied directories, without
counting overlapping paths twice. `--since` is inclusive from midnight UTC.
Text output groups reports by category, oldest first, with review replies in a
separate group. Root and child-agent reports and reviews are included, across
all turns in agent lifetime traces. Child records show agent and parent IDs;
JSON Lines include `agent_id` and `parent_id` (empty for root runs). Related
calls are resolved only in the same run, including its initial history;
missing IDs say `not in this trace`. Rejected reports and missing outcomes are
labelled, never treated as successes. Bad input warns and exits nonzero while
preserving readable records. Reports may contain sensitive task content;
treat their output like the traces themselves.

### Exporting friction to S3

The Rust binary can run a foreground uploader independently of chat:

```bash
reagent friction-export --destination s3://my-private-bucket/reagent/friction/
# Preview pending JSON objects without contacting AWS or changing delivery state:
reagent friction-export --destination s3://my-private-bucket/reagent/friction/ --once --dry-run
```

It scans immediately and then waits `--interval 15m` after each pass. Durations
are positive whole numbers with `ms`, `s`, `m` or `h` units. The normal trace
cache is always included; repeat `--trace-dir DIR` for additional directories
or `--trace-file PATH` for exact custom files. `--once` exits after one pass,
nonzero if scanning or uploading was incomplete. First launch backfills all
retained reports, including root and nested agents, reviews, rejected attempts,
and unknown outcomes. Completed outcomes and review replies update the same
record on later passes. An unfinished trailing JSONL line waits for another pass.

Install the AWS CLI and configure credentials, region and profiles normally
(for example with `AWS_PROFILE`). Create the private bucket beforehand and allow
`s3:PutObject` under the destination prefix, plus any permissions required by
its encryption policy. The exporter neither creates buckets nor lists or deletes
remote objects. AWS diagnostics, credentials and environment are not printed.
Each upload has a two-minute deadline and one AWS attempt; failures are revisited
on the next pass. SIGINT/SIGTERM cancels pending work and exits with status 130.

Objects are deterministic JSON at `<prefix>/v1/records/<record-id>.json`, one
latest snapshot per report or review. IDs hash a JSON tuple of kind, session,
agent, run and report call ID (empty for reviews). Fields include
`schema_version`, `record_id`, `source_revision` (the greatest contributing
trace sequence), attribution, model/build and derived friction content. Raw
traces, local paths, report argument JSON and related tool arguments/output are
excluded. **Summaries, details and review replies can still contain sensitive
task content.** The default cache can include other checkouts; inspect a dry run
before sharing. S3 readers paginate the records prefix and fetch its objects;
there is no shared manifest or incremental change cursor.

Private delivery receipts live in
`<cache>/reagent/friction-export/<destination-hash>/state.json`, protected by a
local destination lock and atomically replaced after successful uploads. Unchanged
content is skipped, and older source revisions cannot replace locally acknowledged
newer ones. A crash between PUT and receipt publication can repeat the same PUT;
delivery is not exactly once. Losing receipts may replay older available snapshots.
Only one authoritative uploader may own each source record: do not upload
overlapping trace copies from separate machines. There is no durable outbox;
keep traces until delivery succeeds. The uploader never changes Git, starts an
agent, or applies fixes.

## Configuration

| Flag | Meaning |
|---|---|
| `--workspace` | Initial directory the tools may see. Defaults to the current one. |
| `--allow-workspace PATH` | Preapprove an exact absolute workspace or prospective destination; repeatable. |
| `--model`, `--provider` | Model to use. Falls back to `REAGENT_MODEL`, then the provider's default. |
| `--reasoning-effort` | Effort from the model's own vocabulary; `auto` for the provider's default. |
| `--auto` | Opt in to Jev routing; off by default. With no explicit target, fallback is Sol/medium. |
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
| `--git-do recipe\|jev\|off` | `git_do` carries out a routine git outcome with a fixed recipe and returns proof. Defaults to `recipe`: the model names the recipe, with no router key needed. `jev` has Jev pick it from English intent and needs `TYPESAFE_API_KEY`; `off` disables the tool. |
| `--max-steps`, `--max-tool-calls` | Optional budgets per run or chat turn. Both default to `0` (unlimited); positive values set limits. |
| `--in-run-compact` | Bounded summaries inside a long run are on by default for new `run` and `chat` sessions; disable with `--in-run-compact=false`. Resume preserves the saved setting. The 40% trigger uses a conservative 1.5× estimate, so it may fire at roughly 27% of measured usage. If skipped, ordinary requests proceed without a new limit. Unknown windows and an overflowing first request cannot be rescued. |
| `--scripted FILE` | Replay recorded model responses instead of calling a provider. |

To route OpenAI requests through a proxy that speaks the Responses API, set
`API_PROXY_URL` to its full endpoint and `API_PROXY_PROVIDER=openai`. Exit
codes are 0 for a completed run, 1 for one that did not complete, and 2 for a
bad invocation.

## Development

```bash
make check    # cargo fmt --check and cargo test, offline, with no keys
make live     # two real API round trips, one per provider; reads .env (or main checkout's .env from a worktree); spends tokens
make tty-check  # build ./reagent and drive the chat in a pseudo-terminal; offline, needs python3
```

GitHub Actions runs the offline Python bench tests, and formats, builds and
tests the Rust implementation on Linux and macOS, on pushes to `main` and on
pull requests.

A test that reaches the internet is a bug. For evaluated repository changes,
use the optional [discovery and offline comparison procedure](docs/reagent-requirement-discovery.md)
and [tests-first review workflow](docs/reagent-task-workflow.md). Neither runs
untrusted candidate code. [`AGENTS.md`](AGENTS.md) holds the
house rules for any agent working here, re:agent included.

**Not yet:** retrieval and a sandbox.
A completed run means the model gave a final answer, not that the task was
done right. See the [autonomous tasks plan](docs/reagent-autonomous-tasks-plan.md)
for proposed longer-task capabilities.
