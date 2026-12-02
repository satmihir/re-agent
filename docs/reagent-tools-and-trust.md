# Tools and trust

You grant tools at launch, and nothing the model says can widen that grant.

| Mode | Tools |
|---|---|
| Default | Reading (`list_files`, `read_file`, `search_text`, `git_inspect`, `view_image`), writing (`edit_file`, `write_file`, `delete_file`, and `generate_image` where it is offered), commands (`exec`, `git_do`), the agent tools, and the workspace tools (`request_workspace_access`, `switch_workspace`) |
| `--read-only` | The same without writing and commands; agents it starts cannot write or run commands either |

The [overview](reagent-overview.md#tools) lists every tool and what turns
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

## Changing workspace during a task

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

## Working in several repositories at once

A Session keeps one active root, but any root it has approved can be used for
a single call without switching. The file tools, `search_text`, `view_image`,
`git_inspect`, `git_do` and `exec` (including `background: true`) take an
optional `workspace`: the exact absolute path of an approved root. Paths and
`cwd` are then resolved inside that root. The root is never inferred from a
path argument. Omitting `workspace`, or naming the active root, behaves as
before. The active root, its `AGENTS.md` (selected roots' files are not loaded
automatically), `load_skill` and `generate_image` do not change.

Start with several roots by preapproving them:

```bash
reagent chat --workspace /repos/app \
  --allow-workspace /repos/lib --allow-workspace /repos/docs
```

A host does the same with `SessionOptions { workspace, allow_workspaces, .. }`.
Each path must be an exact absolute directory, or a prospective destination
whose immediate parent exists. The Session snapshot's `approved_workspaces`
lists the approved roots other than `workspace`, and `workspace` remains the
active root.

To add a root while a Session is running, the model calls
`request_workspace_access` with its exact path. The human approves it as
described above, and the root can then be used through `workspace` in the
same turn, with no switch or restart. Selecting a root that is not approved
returns `permission_required` and never opens a consent prompt. Consent
comes only from `request_workspace_access`.

Grants last as long as the Session opening: they survive `/reset`, `/model` and
compaction, and end when chat exits or the host closes the Session. They are
never saved in the checkpoint, so a resumed Session starts with only its launch
root. To approve other roots again, pass them explicitly on that launch:

```bash
reagent chat --resume ID --allow-workspace /repos/lib
reagent chat --continue --allow-workspace /repos/lib
```

or have the model ask again. The Session API's `resume_session` restores no
grants either. Child agents never inherit grants.

Each root keeps its own state. Read evidence and digests from one root never
authorize an edit in another, even at the same relative path. Results,
effects, file previews and context-GC records name the root a call used, as
do recovery notes for calls a resume found interrupted.

Routing is a tool-level policy, not isolation. It guarantees that the file,
search, image and Git tools stay inside an approved, identity-checked root;
that `.git`, `.env` and `.env.*` stay withheld there; and that `exec` *starts*
in that root. It does not confine what a command does afterwards: `exec`
runs as you, with your whole filesystem and network, exactly as it does in a
single root. Read-only and plan mode apply to every root alike. Confining
commands would need operating-system isolation, such as Landlock or a
macOS sandbox profile, which re:agent does not provide.
