# External MCP tools

Status: milestones 1–5 are implemented. Live-server interoperability smoke
tests are a separate release check.
re:agent is the MCP **client**. The machine running re:agent
connects directly to servers selected by the human, even when the
model runs elsewhere. `localhost` means that machine, not the provider or a
UI attached to `reagent serve`. No inbound listener or change to the Session
socket's protocol for running tools.

## First use

Put named endpoints in `reagent/mcp.json` under the user config directory:

```json
{
  "servers": {
    "notes": {"url": "http://localhost:7331/mcp"},
    "builds": {"url": "https://builds.office.example/mcp", "ca_file": "/etc/office/root.pem"},
    "issues": {"url": "https://issues.example.com/mcp", "bearer_env": "ISSUES_MCP_TOKEN"}
  }
}
```

CLI:

```text
reagent mcp list                       # local configuration only
reagent mcp inspect issues             # negotiate and list, never call a tool
reagent chat --mcp issues --mcp notes  # enable discovery on just these two for this opening
```

- `list` shows alias, endpoint, TLS and auth mode. `inspect` shows the negotiated
  version, tool names and descriptions (with echoed credentials and session IDs
  redacted), or an actionable diagnostic
  (for example, which CA failed to load). Escape terminal controls throughout.
- Same repeatable selection for `run` and `serve`; Session API hosts supply
  names at open, never URLs in a message. No selection means no config read,
  network, new declarations or cache-key change. No implicit workspace config,
  environment discovery, wildcard enablement or server suggested by a model.
- Validate selected entries before opening. Reject duplicate keys, unknown
  fields, invalid names (aliases match `[a-z][a-z0-9_-]{0,31}`), missing
  credentials and invalid endpoints. Snapshot settings for the opening;
  changing them requires reopening. No startup dependency on server uptime.
- Show enabled names and destinations before inference. Selection permits
  discovery and sharing tool metadata with the model, **not** invoking tools.
  Explain that arguments can include conversation or workspace data and results
  can reach providers, Auto routing, history, traces and checkpoints. A local
  server can itself forward data. This is not a sandbox for shell commands.

## Which connections are legal?

| Configured host | HTTP | HTTPS |
| --- | --- | --- |
| Exact `localhost`, canonical `127.0.0.0/8` literal or `[::1]` | Yes | Yes |
| LAN name, private IPv4, IPv6 ULA, VPN or other internal host | No | Yes |
| Public DNS name or public IP | No | Yes |

Do not try to distinguish LAN from internet. They have the same policy.
The exception is for the **connection**, not a string prefix or a DNS answer.

1. Parse once with the HTTP stack's URL parser. Require an absolute HTTP(S)
   URL, host and nonzero effective port. Reject userinfo, query, fragment,
   backslashes, whitespace, controls and escaped or ambiguous authorities.
   Check the original authority too: URL normalization must not turn `127.1`,
   integer, octal or hex hosts into eligible loopback literals. No wildcard,
   unspecified, multicast, link-local or IPv4-mapped IPv6 destinations; check
   resolved addresses as well. `localhost.` and aliases resolving to loopback
   do not qualify for HTTP.
2. Map exact `localhost` case-insensitively to `::1` and `127.0.0.1` directly,
   never through DNS. Dial only checked socket addresses, preserving the URL
   host for Host, SNI and certificate verification. Recheck on each new dial;
   for HTTP verify the peer is loopback before writing any request bytes.
   No second resolution by a generic connector. Address fallback is only for
   establishing a connection, never for replaying a sent request.
3. Use a dedicated direct client per server. Disable redirects (including
   same-origin), proxies, cookies, transparent retries and compression. Every
   MCP message goes to the configured path. Never follow a URL from discovery,
   an event, an error, a resource link or an authentication challenge.
4. HTTPS verifies chain, validity and host/IP against native trust roots or,
   if specified, **only** that server's absolute PEM `ca_file`. No insecure
   switch or HTTP fallback. Use a trusted CA and matching SAN for LAN servers.
   HTTP loopback has no server identity guarantee; another local process could
   take the port. Require HTTPS for bearer auth, including on loopback.

Support anonymous access and one explicit bearer environment variable per
server initially. Read it at open into private client state, validate the header,
never interpolate it into a URL or serialize it with Session config. Never
borrow model credentials, proxy settings, workspace grants or arbitrary headers.
Do not add tokens to child environments; variables already in the launch
environment may be visible to shell commands. Recommend scoped, short-lived
tokens. On 401/403 stop and explain how to reconnect; no credential refresh and
resend. OAuth-only services need a later browser sign-in design covering issuer
trust, resource binding, PKCE and token storage; do not claim support for them.

## What the model sees

Use three ordinary, fixed re:agent tools. Include enabled aliases in the first
tool's description in sorted order. Do not inject server instructions, tool
schemas or descriptions into the system prompt. For example:

```text
mcp_list(server="issues")
  → find_issue: Look up an issue by key …
mcp_describe(server="issues", tool="find_issue")
  → inputSchema: {"type":"object","properties":{"key":{"type":"string"}},"required":["key"]}, revision: "…"
mcp_call(server="issues", tool="find_issue", revision="…", arguments_json="{\"key\":\"APP-42\"}")
  → [human approves] → text and/or structured content
```

This costs an extra discovery round trip compared with declaring every remote
function. In return, a large catalog doesn't consume every Step's context,
remote names cannot shadow built-ins, and changing servers doesn't require
translating arbitrary JSON Schema into each provider's function dialect.
`arguments_json` is a string for that last reason. Parse once as a bounded JSON
object, reject duplicate keys and trailing data, and use that exact parsed value
for review and dispatch. The server validates its schema; never fetch `$ref`s.

`mcp_list` returns bounded summaries with a local page cursor. `mcp_describe`
returns the full selected schema or a size error, never a partial schema. Cache
one complete catalog per live server session, indexed by exact case-sensitive
name. Reject duplicates and incomplete pagination. Bind cursors and revisions
to the opening, server session, catalog generation and relevant selection.
Only call a tool described in the current generation. Invalidate on observed
`notifications/tools/list_changed`, expiry or reconnect. Stale calls fail
locally with instructions to describe again. No revision promises that the
server has not changed behavior.

## Who can call?

Initially only the root of a writable, non-plan conversation Run. Withhold all
three tools in read-only, plan, child, tool-free and scripted/offline execution;
check again at dispatch, including fabricated calls. BTW may retain historical
declarations for prefix reuse but gets no client. Treat every `mcp_call` as a
possible external write, regardless of hints like `readOnlyHint`. It must be the
only ToolCall in its response; reject the whole mixed batch before any dispatch.

Show a trusted prompt, separate from server-supplied text:

```text
Send to issues (https://issues.example.com/mcp, bearer)?
Tool: find_issue
Arguments: {"key":"APP-42"}
This may change external state.   [Allow once] [Deny, default]
```

Show all arguments, escaping controls and bidirectional overrides. If they
cannot be reviewed in full, refuse. Approval is for this pending request only:
opening, Run, ToolCall, exact endpoint, revision and arguments. Recheck after
approval and before send. Neither model text, steering nor server metadata can
approve. No sticky approvals in the first release.

Follow the workspace consent ownership pattern with **separate** MCP request
IDs and registration, pending and resolution methods. Chat owns its prompt;
`serve` requires an explicitly registered human connection. Only that owner
can read the pending payload or resolve it; snapshots/events show pending
status only. No owner (including unattended `run`), disconnect, cancellation,
expiry or stale answer means no send. Don't offer `mcp_call` to a host with no
consent support. Don't hold the Session observation lock while waiting.

## On the wire

Target [MCP 2025-11-25 Streamable HTTP](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)
and [tools](https://modelcontextprotocol.io/specification/2025-11-25/server/tools).
Pin this revision for the first interoperability tests; reject unsupported
negotiated versions explicitly. No stdio process launch, legacy HTTP+SSE,
resources, prompts, sampling, roots, elicitation or tasks.

- Lazily POST JSON-RPC `initialize` with client identity and empty client
  capabilities. Check version and tools capability, then POST
  `notifications/initialized`. Use unique request IDs. Send the negotiated
  `MCP-Protocol-Version` on subsequent requests and echo a validated optional
  `Mcp-Session-Id` only to that endpoint. Never put either server instructions
  or session IDs in model context.
- POST `tools/list` through `nextCursor` to completion; POST `tools/call` once
  with the original name and parsed `arguments`. Advertise `application/json`
  and `text/event-stream`. Accept 202 without a body for notifications, not
  as a tool result. Handle both a JSON response and SSE on the POST, including
  split UTF-8, comments and multiline data. Require one matching final response;
  stop at it. No background GET, replay or stream resumption. Handle ping,
  ignore unknown notifications and reject unsupported server requests with
  JSON-RPC method-not-found. No server-initiated local actions.
- Serialize operations per server. Invalidate on session 404; a later explicit
  discovery can initialize again. Best-effort bounded DELETE for live session
  IDs on Reset or close; 405 is fine. Workspace switch drops live clients and
  revisions; the human's opening selection remains visible. Resume requires
  explicit reselection. Never restore approvals, tokens or protocol sessions
  from checkpoints. Historical ToolResults remain data, not authority.

Starting limits: 5 s connect, 15 s total discovery, 60 s call, 2 min consent.
Apply monotonic deadlines including DNS, pagination and stream reads; progress
never extends them. Cap discovery at 32 pages, 1,000 tools and 2 MiB aggregate;
reject cursor cycles. Cap arguments at 16 KiB, schema at 32 KiB, call response
at 1 MiB including SSE framing, and JSON depth at 64. Enforce while reading,
not after buffering. Bound headers and event count too. Cancel blocked I/O on
Run cancellation. These are client limits, not protocol guarantees.

## Outcomes and recovery

| Observation | What re:agent records |
| --- | --- |
| Denied, stale, invalid input or failed before dispatch | Not sent; give a specific corrective message. |
| Valid `CallToolResult` | Server-reported success or `isError`; neither proves absence of side effects. |
| Request may have been sent, but no trustworthy result (including timeout, malformed reply, cancellation or crash) | Effects uncertain; stop the Run and require inspection before another attempt. |

Keep JSON-RPC errors distinct from `isError`. Report the protocol code, not
raw HTTP error bodies; if execution cannot be ruled out use the uncertain path.
Never automatically retry a ToolCall, even on authentication failure or 404.
Use the existing accepted-call and result checkpoint boundaries so recovery
never replays an interrupted call. Best-effort `notifications/cancelled` for an
outstanding request is not rollback.

Return bounded text and `structuredContent` as untrusted ToolResult data with
alias, tool, status and explicit omissions. Preserve complete JSON or omit it;
truncate text at UTF-8 boundaries to fit a 32 KiB encoded result. Mark omitted
images, audio, resources and unsupported blocks, even when nothing remains.
Do not render active content, follow links, create files or confer edit evidence.
Do not let a display omission turn a known completed call into a retry prompt.

After an approved transport attempt, `mcp.call.finished` traces alias, tool,
post-approval latency, body byte counts, outcome code and omissions, not
transport bodies, headers, tokens, session IDs or raw connector errors. The
request count reflects handoff to HTTP, not delivery; the response count is
only what the client read. Apply credential redaction before publishing
remote content, including echoed credentials.
Normal ToolCall and ToolResult history is sensitive even for denied calls;
redaction cannot guarantee removal of arbitrary secrets supplied by a model
or server. Approval controls transmission to MCP, not prior provider use.

## Implementation contract

The following decisions are for v1. Implement one numbered milestone below at
a time; stop after its checks. Use the existing crate, dependencies, tool loop,
consent ownership pattern and checkpoint format. No plugin framework, new
provider tool dialect, parallel execution path or second recovery log.

### Opening and declarations

- `cli.rs` and `session_api/types.rs`: map repeatable `--mcp NAME` to
  `SessionOptions.mcp_servers: Vec<String>` (default empty). Reject duplicate
  selections and unknown names. Reject selection with scripted, read-only or
  tool-free launches before loading credentials. Plan can end in the same
  Session, so retain selection but expose nothing until it ends. `--no-exec`
  controls local commands, not MCP. `run` offers discovery only; `chat`,
  `serve` and embedded Session hosts support consent. Availability of a live
  consent owner affects dispatch, not the tool prefix.
- Config shape is exactly the opening example: required `servers` object,
  required string `url`, optional nonempty strings `ca_file` and `bearer_env`
  (environment name `[A-Za-z_][A-Za-z0-9_]*`), no nulls. Reject `ca_file`
  on HTTP. `list` needs no token or CA contents; `inspect NAME` resolves only
  NAME. Missing file means empty list, not successful selection. Use the same
  platform config directory as sign-in. Never search relative to the project.
- `runtime.rs` / `tools.rs`: attach private live state to the root Session's
  `ToolState`, initially absent. Pass only sorted aliases and host consent
  capability to declaration construction. In `tools::specs`, append after
  cloning `cached_specs`, before `host_specs`; reserve all three names in
  `tools::builtin` even when disabled. Do not mutate cached specs or extend
  `SELECTABLE`. Keep ordinary per-request declaration hashing. Recompute the
  projection on open/resume, never from old history. Do not copy clients or
  grants into agent forks, BTW captures or model-switch candidates.
- Reset retains the opening's selected settings but starts with empty live
  clients and a new consent registration. Retire the old clients only after
  successful replacement. On successful workspace switch clear catalog and
  client state; a failed switch changes nothing. Model changes alone do not
  grant, revoke or reconnect. No network traffic from rendering, snapshots,
  declaration construction or context measurement.

### Model contract

Add these three input schemas in `rust/src/schemas/` and register their literal
bytes in `schemas.rs`. The keys below are tool names, not part of the schemas.
All are root-only. Use declaration effects `read`, `read`, `write` respectively;
explicitly gate discovery too. Validate independently of provider validation.

```json
{
  "mcp_list": {
    "type": "object", "additionalProperties": false,
    "properties": {"server": {"type": "string"}, "cursor": {"type": "string"}},
    "required": ["server"]
  },
  "mcp_describe": {
    "type": "object", "additionalProperties": false,
    "properties": {"server": {"type": "string"}, "tool": {"type": "string"}},
    "required": ["server", "tool"]
  },
  "mcp_call": {
    "type": "object", "additionalProperties": false,
    "properties": {
      "server": {"type": "string"}, "tool": {"type": "string"},
      "revision": {"type": "string"}, "arguments_json": {"type": "string"}
    },
    "required": ["server", "tool", "revision", "arguments_json"]
  }
}
```

All supplied strings must be nonempty. Require a selected alias and an exact
catalog name (1–128 ASCII characters from `[A-Za-z0-9_.-]`). Reject a reserved
workspace override, even if dispatch normally strips it. Inside `arguments_json`
`workspace` is ordinary remote data. Reject duplicate keys at every nesting
level before conversion to `Value`. Never forward the alias, cursor, revision,
consent identifier, local workspace or provider ToolCall ID as MCP parameters.

Examples of `ToolOutcome.data` in declaration order, for the same catalog:

```json
[
  {"server":"issues","tools":[{"tool":"find_issue","description":"Look up an issue by key"}],"next_cursor":null},
  {"server":"issues","tool":"find_issue","description":"Look up an issue by key","input_schema":{"type":"object","properties":{"key":{"type":"string"}},"required":["key"]},"revision":"r1"},
  {"server":"issues","tool":"find_issue","text":["Open"],"structured_content":{"state":"open"},"omitted":[]}
]
```

- `list` without a cursor and `describe` may populate an empty catalog. Fetch
  all remote pages before publishing any, starting with `{}` then sending only
  `{"cursor":...}`. Sort by name, page locally at 25 entries, summarize each
  description at 512 UTF-8 bytes (absent means empty). Use fewer entries if
  needed to fit 32 KiB encoded data. Return a string cursor or null. Report
  actual omissions via `truncated`; pagination alone is not truncation.
- Expire the catalog five minutes after completion (monotonic). Use fresh
  opaque UUIDs for local cursors and revisions, stable per page and described
  tool within this generation. Keep the corresponding lookup tables with the
  catalog. Invalidate them together. A cursor lookup or call never triggers
  refresh. `describe` exposes the full description and object `inputSchema`;
  reject if the combined encoded data exceeds 32 KiB. Never issue a revision
  for a failed description. On expiry during review, require a new description
  and a new approval. Do not poll while idle.
- Send `tools/call` params `{"name":"find_issue","arguments":{"key":"APP-42"}}`
  for the example. Keep text blocks in order. Missing or omitted structured
  content is null. `omitted` lists distinct omitted kinds, e.g. `image`,
  `text`, `structured_content`. Reserve space for omission markers before
  clipping text. A valid result with only omitted content still completes.

### Consent and dispatch

`session_api/consent_types.rs` and `mcp_consent.rs` follow the workspace guard's
RunRef, owner lifetime, receipt and timeout conventions. Keep the two owners
independent. Add these socket methods in `session_socket.rs` with the same
names on the Session API (registration returns the guard to Rust callers):

| Method | Params | Success payload on socket |
| --- | --- | --- |
| `register_mcp_consent` | `{}` | `{}`; retain guard on connection |
| `get_pending_mcp_call` | `{}` | null or request below |
| `resolve_mcp_call` | `{request_id, approval, decision}` | `{request_id, approval, decision}` receipt, not proof of execution |

`approval` is `{approval_id, run, deadline_at_ms}` with a fresh UUID, existing
`RunRef` and Unix milliseconds. Pending request is `{approval, call_id, server,
endpoint, auth_mode, tool, revision, arguments}`. `arguments` is the validated
object; `auth_mode` is `anonymous` or `bearer`. Decisions are `allow_once` or
`deny`. Scope receipt IDs to this opening and owner. Identical retries return
the same receipt, not another permit. Conflicting reuse, stale approval or
second owner fails with conflict; nonowner reads/answers get `permission_denied`.
No socket method accepts a replacement endpoint or arguments.

1. In `run_loop.rs` extend the existing whole-batch rejection before entering
   the dispatch loop. Keep the normal `save_run("tool", call_id)` barrier.
   Pass the actual Run and ToolCall identity to the consent path, never take
   them from model arguments. `tools.rs` checks authority, revision and bounds
   before publishing a single immutable pending request. No owner: fail now.
2. `chat.rs` registers on open and replacement. Display that request, not
   reconstructed model text. Never silently truncate or accept ordinary chat
   input as a decision. Wait on the consent guard, not the Session mutex.
3. `pending → denied | withdrawn | allowed`. Deadline, owner loss or Run
   cancellation can withdraw even an allowed request until dispatch claims
   it. Under the consent lock, recheck owner, cancellation, monotonic deadline
   and exact pending identity and consume the permit once, after revalidating
   authority and revision. This claim ends the withdrawal window. Release the
   lock before I/O. A late decision cannot affect a subsequent call. After
   claim, cancellation cannot promise rollback. Clear pending state on every
   exit. A crash while waiting already crossed the checkpoint barrier: accept
   conservative unknown recovery rather than adding a second durable phase.

### Result mapping

Use `tools::outcome` / `tools::fail`, then the usual `record_result` once.
Successful rows use `ok=true, code=ok`; all other rows use `ok=false`. Preserve
existing earlier loop errors for unavailable tools, mixed batches and plan mode.

| Case | Code | Effect | Data |
| --- | --- | --- | --- |
| List or describe succeeds | `ok` | `none` | example above |
| Invalid shape, unknown alias/tool, stale cursor/revision | `invalid_arguments`, `permission_denied`, `mcp_tool_not_found`, `mcp_stale` respectively | `none` | null |
| No owner, deny, withdrawal or consent timeout | `permission_denied` | `none` | null |
| Discovery or proven pre-send failure | `mcp_transport`, `mcp_protocol`, `mcp_auth`, `mcp_limit` or `mcp_timeout` | `none` | null |
| Valid result, `isError` false or absent | `ok` | `applied` | call data |
| Valid result, `isError` true | `mcp_tool_error` | `applied` | same call data |
| Sent, no valid result, including HTTP or RPC rejection | `mcp_effect_unknown` | `unknown` | null or `{"rpc_code":-32603}` with actual numeric code |

`applied` means the invocation ran, not that a particular mutation succeeded.
Once request bytes may have left, the last row takes precedence over timeout,
auth, limit and cancellation diagnostics. Include a safe cause in `message`.
Invalidate expired sessions even on this path. Preserve the loop's existing
unknown-effect stop and cancellation handling and `checkpoint::recover`'s
`recovery_effect_unknown` versus `not_executed` distinction. Do not infer file
effects from remote success. A failed result save is a persistence failure,
never permission to resend.

## Implementation and release checks

For each milestone, list files and responsibilities first, add the boundary
checks below with the implementation, run `make check`, report and stop. Update
user docs and the overview as each public behavior ships. No new dependencies.

1. **Local configuration.** Start in `rust/src/mcp.rs` and `cli.rs` with
   `mcp list` only. Test absent config, duplicate keys, alias ordering, invalid
   authorities, and listing with an unset token variable. Assert listing opens no connection
   and prints neither secret values nor the contents of invalid fields.
2. **Connect and inspect.** Add `mcp inspect NAME`, negotiation, JSON and SSE
   responses and paginated discovery. Use existing Hyper/rustls dependencies,
   not provider retry/auth machinery. Assert request order, headers, unique IDs,
   handling of 202, wrong versions, split events, cyclic cursors and limits.
   Test loopback literals, deceptive host spellings, mixed DNS,
   proxy bypass, redirects, CA isolation, bad SANs and missing credentials.
   Prove disallowed requests send zero bytes to a second listener.
3. **Discovery in a Run.** Keep live state with the Session owner, outside
   serialized configuration. Add fixed declarations in `tools.rs` and raw
   schemas in `schemas.rs`. Test cache stability when disabled, all provider
   encoders, pagination, collisions, invalidation and untrusted metadata.
   Interleave two Sessions with different aliases and a disabled third one;
   inspect actual provider requests for cross-contamination. Verify stale
   cursors fail without I/O. Do not declare `mcp_call` yet.
4. **Consent.** Add the typed consent operations in `session_api` and
   `session_socket.rs`. Exercise with an in-process pending request and two
   socket connections. Test owner isolation, duplicate decisions, cancellation,
   deadline, disconnect races and Reset. No invocation tool or remote send yet.
5. **Invocation.** Wire chat, then enable the tool. Enforce batch rules in
   `run_loop.rs` and authority in `tools.rs`. Verify zero `tools/call` requests
   for forged child calls, changed arguments, stale revisions and mixed batches;
   exactly one for approval. Test `isError`, cancellation and crash/resume. Have a
   fixture apply a change then drop the reply: assert one request, uncertain
   effects and no replay. Verify the next model request sees bounded content
   and no transport credentials. Exercise the actual terminal prompt in the
   tty suite (`bench/tty/check.py`, `make tty-check`): deny by default,
   display escaped arguments, allow once, then require a fresh decision.

Keep automated tests offline with local listeners on ephemeral ports. Before
release, separately smoke-test a real local HTTP server, a private-CA LAN
server and a public HTTPS server, including a stateful server and a stateless
one. Record versions and auth modes tested. Never treat offline fixtures as
proof of live interoperability.
