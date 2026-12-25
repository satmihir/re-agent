"""Drive the real reagent binary in a pseudo-terminal and check the screen.

    python3 bench/tty/check.py BINARY [SCENARIO ...]

`make tty-check` builds the binary and runs every scenario. Most start
`reagent chat --scripted`; startup scenarios use a local HTTP fixture and real
checkpoints, and MCP consent uses local provider and MCP endpoints.
Each runs in a pty of a fixed size, answers the terminal queries a
real terminal would, and interprets the output with an
independent emulator (vt.py). Screens marked `show` are printed so a reviewer
can see them; `expect` steps fail the run.

What this catches that the Go suite cannot: real file-descriptor behaviour
(blocking modes, short writes, the kernel's pty buffer), real concurrency
between the binary's goroutines and the terminal, and the cursor-report round
trip. It is offline: no network, no API keys.

It is still not a real terminal: macOS Terminal, iTerm2 and tmux each have
quirks (resize reflow especially), so UI changes still deserve a manual look.
"""

import codecs
import zlib
import fcntl
import hashlib
import http.server
import json
import os
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vt import Terminal  # noqa: E402

RULE = "─"
WRITING_PHRASE_PATTERN = "(?:" + "|".join(re.escape(phrase) for phrase in (
    "Transmuting caffeine into questionable code…",
    "Pouring unstable compounds into production…",
    "Writing equations the universe hasn't approved…",
    "Adding another ingredient to the primordial soup…",
    "Documenting the explosion as an expected result…",
)) + ")"


def reply(text):
    return {"blocks": [{"kind": "text", "text": text}]}


def tool(text, call_id, name, arguments):
    return {"blocks": [{"kind": "text", "text": text},
                       {"kind": "tool_call", "call": {"call_id": call_id, "name": name,
                                                      "arguments": json.dumps(arguments)}}]}


LONG_REPLY = "\n".join("reply line %02d of a long answer" % i for i in range(1, 41))
LONG_AGENT_NAME = "long-worker-" + "a" * 48

MCP_TOOL = "record_note"
MCP_ARGUMENTS = {"note": "before\x1b[9666m\nafter\u202e"}
MCP_RESULT = "Loopback note recorded."
MCP_DENIED = "Default denial returned to the model."
MCP_ALLOWED = "Approved call returned to the model."
MCP_REPEAT_DENIED = "Repeat call required its own decision."

EXEC_TAIL_SCRIPT = """import json
import os
import pathlib
import signal
import sys
import time


def wait(name):
    deadline = time.monotonic() + 25
    while not pathlib.Path(name).exists():
        if time.monotonic() > deadline:
            raise RuntimeError("tty fixture gate not released: " + name)
        time.sleep(0.01)


if sys.argv[1] == "second":
    print("CHAIN fresh output", flush=True)
    wait("tail-finish")
elif sys.argv[1] == "queue":
    pathlib.Path("queue-started").touch()
    print("QUEUE gate ready", flush=True)
    wait("queue-finish")
elif sys.argv[1] == "agent":
    pathlib.Path("child-started").touch()
    print("PRIVATE CHILD EXEC", flush=True)
    wait("child-finish")
elif sys.argv[1] == "cancel":
    print("CANCEL transient output", flush=True)
    wait("tail-finish")
elif sys.argv[1] == "stalled":
    def terminated(signum, frame):
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        pathlib.Path("stall-terminated").write_text(str(time.monotonic()))
        os._exit(0)

    signal.signal(signal.SIGTERM, terminated)
    pathlib.Path("stall-started").write_text(json.dumps({"pid": os.getpid(), "time": time.monotonic()}))
    number = 0
    while True:
        print(f"STALLED output {number:04d} " + "x" * 90, flush=True)
        number += 1
        time.sleep(0.05)
else:
    print("TAIL stdout 1", flush=True)
    wait("tail-partial")
    sys.stderr.write("TAIL stderr partial")
    sys.stderr.flush()
    wait("tail-lines")
    sys.stderr.write("-done\\n")
    sys.stderr.flush()
    for number in range(2, 8):
        time.sleep(0.5)
        suffix = " " + "x" * 150 + "HIDDEN-END" if number == 7 else ""
        print(f"TAIL stdout {number}" + suffix, flush=True)
    wait("tail-chain")
"""

EXEC_TAIL_FIRST_STDOUT = "".join(f"TAIL stdout {number}\n" for number in range(1, 7)) + "TAIL stdout 7 " + "x" * 150 + "HIDDEN-END\n"

# Each scenario: a scripted model, a terminal size, and steps.
#   ("type", text)              keys one at a time
#   ("key", name)               enter, ctrl-c, ctrl-u, esc, left, up
#   ("paste", text)             a bracketed paste
#   ("wait", text, seconds)     until text is on screen or in scrollback
#   ("wait_status", text, seconds) wait for text below the last drawn prompt rule
#   ("wait_absent", text, seconds) wait until transient screen text disappears
#   ("release_file", name)      release an exec fixture's workspace file gate
#   ("mcp_calls", count)        assert the loopback tools/call request count
#   ("stall_exec_timeout",)     observe exec termination without reading the pty
#   ("animate", seconds)        assert bubble and elapsed time advance while held
#   ("idle", seconds)           let output settle
#   ("resize", rows, cols)
#   ("show", label)             print the screen
#   ("expect", check, *args)    see CHECKS below
#   ("wait_check", check, *args) wait for a CHECKS invariant, at most 5 seconds
#   ("restart", kind)           new chat with shared HOME, using an alias or isolated workspace
SCENARIOS = {
    "startup-bare": {
        "startup_argv": [],
        "startup_selected": None,
        "steps": [
            ("wait_status", "gpt-6.2-sol / high", 5),
            ("expect", "screen_has", "re:agent"),
            ("expect", "screen_has", "session ID:"),
            ("type", "First bare startup message."), ("key", "enter"),
            ("wait", "Startup follow-up accepted.", 5),
            ("wait_status", "gpt-6.2-sol", 5),
            ("show", "Bare reagent opens chat and accepts its first real offline request"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    },
    "startup-continue": {
        "startup_argv": ["--continue"],
        "startup_seeds": [("current", "Older workspace conversation."),
                          ("current", "Latest workspace conversation."),
                          ("other", "Newer unrelated conversation.")],
        "startup_selected": 1,
        "steps": [
            ("wait_status", "gpt-6.2-sol", 5),
            ("type", "Continue the saved conversation."), ("key", "enter"),
            ("wait", "Startup follow-up accepted.", 5),
            ("wait_status", "gpt-6.2-sol", 5),
            ("show", "Continue restores this workspace's latest history, not the newest unrelated session"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    },
    "startup-continue-workspace": {
        "startup_argv": ["chat", "--continue", "--workspace", "workspace-alias"],
        "startup_alias": True,
        "startup_seeds": [("current", "Conversation selected through a workspace alias."),
                          ("other", "Newer conversation outside the selected workspace.")],
        "startup_selected": 0,
        "steps": [
            ("wait_status", "gpt-6.2-sol", 5),
            ("type", "Continue through a symlinked workspace."), ("key", "enter"),
            ("wait", "Startup follow-up accepted.", 5),
            ("wait_status", "gpt-6.2-sol", 5),
            ("show", "Explicit chat --continue accepts a canonical-equivalent --workspace selector"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    },
    "startup-picker": {
        "startup_argv": ["--resume"],
        "startup_seeds": [("current", "Older local conversation."),
                          ("other", "Newest cross-workspace conversation.")],
        "startup_selected": 1,
        "size": (24, 110),
        "steps": [
            ("wait", "Resume session", 5),
            ("wait_regex", r"\d{4}-\d{2}-\d{2} \d{2}:\d{2}", 5),
            ("expect", "screen_has", "Newest cross-workspace conversation."),
            ("show", "Resume picker shows dated session previews across workspaces"),
            ("key", "enter"), ("wait_status", "gpt-6.2-sol", 5),
            ("type", "Follow up after choosing a session."), ("key", "enter"),
            ("wait", "Startup follow-up accepted.", 5),
            ("wait_status", "gpt-6.2-sol", 5),
            ("show", "The picked conversation accepts its next message with restored history"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    },
    "startup-picker-page-narrow": {
        "startup_argv": ["--resume"],
        "startup_seeds": [("current", f"Page seed {number}.") for number in range(1, 10)],
        "startup_selected": 3,
        "size": (12, 60),
        "steps": [
            ("wait", "Resume session · 1/2", 5),
            ("expect", "screen_has", "Next page"),
            ("expect", "screen_has", "Page seed 9."),
            ("show", "A short, narrow terminal keeps startup paging controls visible"),
            ("key", "down"), ("key", "down"), ("key", "down"),
            ("key", "down"), ("key", "down"), ("key", "enter"),
            ("wait", "Resume session · 2/2", 5),
            ("expect", "screen_has", "Previous page"),
            ("expect", "screen_has", "Page seed 4."),
            ("key", "down"), ("key", "down"), ("key", "down"),
            ("key", "down"), ("key", "enter"),
            ("wait", "Resume session · 1/2", 5),
            ("key", "down"), ("key", "down"), ("key", "down"),
            ("key", "down"), ("key", "down"), ("key", "enter"),
            ("wait", "Resume session · 2/2", 5),
            ("show", "Startup selection can page forward, back, then select an older Session"),
            ("key", "enter"), ("wait_status", "gpt-6.2-sol", 5),
            ("type", "Continue the paged conversation."), ("key", "enter"),
            ("wait", "Startup follow-up accepted.", 5),
            ("wait_status", "gpt-6.2-sol", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    },
    "startup-picker-cancel": {
        "startup_argv": ["--resume"],
        "startup_seeds": [("current", "Cancel leaves this session untouched.")],
        "steps": [
            ("wait", "Resume session", 5),
            ("show", "Escape cancels startup selection without opening a fresh Session"),
            ("key", "esc"), ("exit", 0, "", 5),
        ],
    },
    "startup-picker-empty": {
        "startup_argv": ["--resume"],
        "steps": [("exit", 2, "no saved", 5)],
    },
    "startup-continue-empty": {
        "startup_argv": ["--continue"],
        "steps": [("exit", 2, "no saved", 5)],
    },
    "web-search-progress-and-sources": {
        "web_search": True,
        "size": (28, 100),
        "steps": [
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "what is new in rust"), ("key", "enter"),
            ("wait", "searching the web", 5),
            ("show", "The provider's hosted search is shown while it runs"),
            ("release", "advance"),
            ("wait", "Rust 1.100 is current.", 5),
            ("wait", "1. Announcing Rust 1.100.0 · https://blog.rust-lang.org/2026/11/12/", 5),
            ("show", "The reply lists the sources it cites"),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "line_count", "Rust 1.100 is current.", 1),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-fast-service-tier": {
        "fast": True,
        "size": (28, 110),
        "steps": [
            ("wait_status", "  gpt-6.1-sol / medium", 5),
            ("expect", "screen_lacks", "fast"),
            ("type", "/status"), ("key", "enter"),
            ("wait", "fast       off", 5),
            ("type", "default service"), ("key", "enter"),
            ("wait", "Fast fixture reply 1.", 5),
            ("type", "/fa\t"), ("wait_regex", "^❯ /fast$", 5),
            ("type", "on\t"), ("wait_regex", "^❯ /fast on$", 5),
            ("key", "enter"), ("wait", "fast mode on (higher token rates)", 5),
            ("wait_status", "fast · gpt-6.1-sol / medium", 5),
            ("type", "/fast sideways"), ("key", "enter"),
            ("wait", "usage: /fast [on|off]", 5),
            ("type", "/status"), ("key", "enter"),
            ("wait", "fast       on (higher token rates)", 5),
            ("type", "priority service after invalid argument"), ("key", "enter"),
            ("wait", "Fast fixture reply 2.", 5),
            ("wait_status", "fast · gpt-6.1-sol / medium", 5),
            ("show", "Fast keeps model/effort, discloses higher rates, and survives invalid arguments"),
            ("type", "/fast of\t"), ("key", "enter"),
            ("wait", "fast mode off", 5),
            ("wait_status", "  gpt-6.1-sol / medium", 5),
            ("type", "/fast on extra"), ("key", "enter"),
            ("type", "ordinary service again"), ("key", "enter"),
            ("wait", "Fast fixture reply 3.", 5),
            ("type", "/fast"), ("key", "enter"),
            ("wait_status", "fast · gpt-6.1-sol / medium", 5),
            ("type", "/fast"), ("key", "enter"),
            ("wait_status", "  gpt-6.1-sol / medium", 5),
            ("show", "Off omits priority from the next request; bare /fast toggles both ways"),
            ("type", "/fast on"), ("key", "enter"),
            ("wait_status", "fast · gpt-6.1-sol / medium", 5),
            ("type", "/model claude-haiku-5-5"), ("key", "enter"),
            ("wait_status", "  claude-haiku-5-5", 5),
            ("type", "/fast on"), ("key", "enter"),
            ("wait", "fast mode is not supported for claude-haiku-5-5", 5),
            ("type", "/status"), ("key", "enter"),
            ("wait_status", "  claude-haiku-5-5", 5),
            ("show", "Switching to an unsupported model disables Fast and rejects explicit enable"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
            ("expect", "all_count", "usage: /fast [on|off]", 2),
        ],
    },
    "chat-api-reset-next-turn": {
        "script": [reply("Source opening reply."), reply("Successor opening reply.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "source question"), ("key", "enter"),
            ("wait", "Source opening reply.", 5),
            ("type", "/reset"), ("key", "enter"),
            ("wait", "fresh session; the conversation so far is no longer sent", 5),
            ("type", "successor question"), ("key", "enter"),
            ("wait", "Successor opening reply.", 5),
            ("type", "/status"), ("key", "enter"),
            ("wait", "session    1 turn", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "API Reset replaces the opening, preserves the script cursor and accepts the next turn"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-mcp-registered-read": {
        "mcp_consent": True,
        "registered_read": True,
        "steps": [
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "Read the note."), ("key", "enter"),
            ("wait", MCP_ALLOWED, 5), ("mcp_calls", 1),
            ("expect", "raw_lacks", "MCP consent"),
            ("show", "Registered MCP read completes without a consent picker"),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    },
    "chat-mcp-consent": {
        "mcp_consent": True,
        "size": (28, 100),
        "steps": [
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "Try recording a note."), ("key", "enter"),
            ("wait_check", "screen_has", "❯ 2  Deny"),
            ("expect", "mcp_review"),
            ("expect", "raw_lacks", "\x1b[9666m"), ("expect", "raw_lacks", "\u202e"),
            ("mcp_calls", 0),
            ("show", "MCP consent shows the exact escaped arguments and defaults to Deny"),
            ("key", "enter"), ("wait", MCP_DENIED, 5),
            ("mcp_calls", 0),
            ("type", "/reset"), ("key", "enter"),
            ("wait", "fresh session; the conversation so far is no longer sent", 5),
            ("type", "Ask again in the new Session."), ("key", "enter"),
            ("wait_check", "screen_has", "❯ 2  Deny"),
            ("type", "\x1b[I\x1b[O\x1b[12;34R"), ("type", "y1q\t"),
            ("paste", "Allow once\r\x1b[A\r"),
            ("expect", "screen_has", "❯ 2  Deny"),
            ("expect", "mcp_review"), ("mcp_calls", 0),
            ("key", "up"), ("wait_check", "screen_has", "❯ 1  Allow once"),
            ("mcp_calls", 0),
            ("key", "enter"), ("wait", MCP_ALLOWED, 5),
            ("mcp_calls", 1),
            ("type", "Repeat the identical call."), ("key", "enter"),
            ("wait_check", "screen_has", "❯ 2  Deny"),
            ("expect", "mcp_review"), ("mcp_calls", 1),
            ("show", "Allow once after Reset sends one call; the identical next call needs fresh consent"),
            ("key", "enter"), ("wait", MCP_REPEAT_DENIED, 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("mcp_calls", 1),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    },
    "chat-api-workspace-deny-reset-allow": {
        "workspace_consent": "deny",
        "script": [tool("First human request.", "first", "request_workspace_access", {"path": "__CONSENT__"}),
                   reply("Human denial returned to the model."),
                   tool("Successor human request.", "second", "request_workspace_access", {"path": "__CONSENT__"}),
                   reply("Successor human approval returned to the model.")],
        "size": (28, 100),
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "request consent"), ("key", "enter"),
            ("wait", "Workspace consent", 5),
            ("expect", "screen_has", "❯ 2  Deny"),
            ("show", "Typed consent starts at Deny and discloses the exact human destination"),
            ("key", "enter"), ("wait", "Human denial returned to the model.", 5),
            ("type", "/reset"), ("key", "enter"),
            ("wait", "fresh session; the conversation so far is no longer sent", 5),
            ("type", "request successor consent"), ("key", "enter"),
            ("wait", "Successor human request.", 5),
            ("wait", "Workspace consent", 5),
            ("expect", "screen_has", "❯ 2  Deny"),
            ("key", "up"), ("key", "enter"),
            ("wait", "Successor human approval returned to the model.", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "Reset explicitly registers the successor human reader; the second request can be allowed"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-workspace-noise": {
        "workspace_consent": "noise",
        "agents": True,
        "size": (28, 100),
        "steps": [
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "request consent"), ("key", "enter"),
            ("wait", "Workspace consent", 5),
            ("refresh_picker",),
            ("type", "\x1b[I\x1b[O\x1b[12;34R"),
            ("type", "y1q\t"), ("paste", "yes\nallow\n"),
            ("expect", "screen_has", "❯ 2  Deny"),
            ("expect", "screen_lacks", "Approved workspace selected."),
            ("show", "Terminal responses, typing and pasted text leave approval pending at Deny"),
            ("key", "up"), ("key", "enter"),
            ("wait", "Approved workspace selected.", 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "follow up"), ("key", "enter"),
            ("wait", "Follow-up after approval works.", 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("show", "Explicit approval permits switching workspaces and the next chat turn"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-workspace-small-terminal": {
        "workspace_consent": "small",
        "script": [tool("Cannot display approval.", "access", "request_workspace_access", {"path": "__CONSENT__"}),
                   reply("Must not fabricate a human denial.")],
        "size": (6, 100),
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "request consent"), ("key", "enter"),
            ("wait", "workspace approval could not be displayed", 5),
            ("wait", "cancelled", 5),
            ("resize", 28, 100),
            ("wait_status", "scripted / low", 5),
            ("expect", "screen_lacks", "workspace access was not approved"),
            ("expect", "screen_lacks", "Must not fabricate a human denial."),
            ("show", "An undersized terminal reports unavailable approval and cancels, rather than recording Deny"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-workspace-capacity": {
        "workspace_consent": "capacity",
        "script": [tool("Human request at receipt capacity.", "capacity", "request_workspace_access", {"path": "__CONSENT__"}),
                   reply("Must not silently continue.")],
        "size": (28, 110),
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "/plan\r" * 255 + "ask at capacity\r"),
            ("wait", "Workspace consent", 8), ("key", "enter"),
            ("wait", "workspace consent receipt/input capacity exhausted", 5),
            ("wait", "cancelled", 5), ("idle", 0.2),
            ("expect", "all_lines", ["Checkpoints are disabled, so it cannot be resumed", "cancelled"]),
            ("expect", "screen_lacks", "Must not silently continue."),
            ("expect", "screen_lacks", "your next message continues"),
            ("wait_status", "scripted / low", 5),
            ("show", "Full consent receipt capacity cancels the Run and explains checkpointless stop, rather than reopening a stuck picker"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-workspace-withdrawal": {
        "workspace_consent": "withdraw",
        "script": [tool("Waiting for the first human.", "first", "request_workspace_access", {"path": "__CONSENT__"}),
                   tool("Waiting for the successor human.", "second", "request_workspace_access", {"path": "__CONSENT__"}),
                   reply("Approval after withdrawal works.")],
        "size": (28, 100),
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "first human request"), ("key", "enter"),
            ("wait", "Workspace consent", 5),
            ("signal", signal.SIGINT),
            ("wait", "cancelled", 5), ("idle", 0.2),
            ("show", "Backend Run cancellation withdraws the picker without a keyboard answer"),
            ("expect", "region_after_output"),
            ("type", "/reset"), ("key", "enter"),
            ("wait", "fresh session; the conversation so far is no longer sent", 5),
            ("type", "successor human request"), ("key", "enter"),
            ("wait", "Waiting for the successor human.", 5), ("idle", 0.2),
            ("key", "up"), ("key", "enter"),
            ("wait", "Approval after withdrawal works.", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "A withdrawn old approval cannot answer the successor request"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-automatic-compaction": {
        "api_compact": "automatic",
        "size": (28, 110),
        "steps": [
            ("wait_status", "gpt-6.1-sol / medium", 5),
            ("type", "source task"), ("key", "enter"),
            ("wait", "API source reply.", 5),
            ("type", "next literal task"), ("key", "enter"),
            ("wait", "API ordinary reply.", 5),
            ("expect", "all_lines", ["context 80% of the window; compacting before this turn", "compacted:", "API ordinary reply."]),
            ("type", "/status"), ("key", "enter"),
            ("wait", "session    1 turn", 5),
            ("wait_status", "gpt-6.1-sol / medium", 5),
            ("show", "The Session owner summarizes at 80%, then applies the intended literal message"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-manual-compaction-cancel": {
        "api_compact": "manual",
        "size": (28, 110),
        "steps": [
            ("wait_status", "gpt-6.1-sol / medium", 5),
            ("type", "source task"), ("key", "enter"),
            ("wait", "API source reply.", 5),
            ("type", "/compact"), ("key", "enter"),
            ("wait", "compacting context", 5), ("idle", 0.3),
            ("type", "discard summary typeahead"), ("key", "enter"),
            ("idle", 0.1), ("key", "ctrl-c"),
            ("wait", "control not applied:", 5), ("idle", 0.2),
            ("type", "new explicit task"), ("key", "enter"),
            ("wait", "API ordinary reply.", 5),
            ("wait_status", "gpt-6.1-sol / medium", 5),
            ("show", "Ctrl-C cancels the exact summary control, discards typeahead and leaves the next Run usable"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-plan-keep": {
        "script": [reply("<plan>\nCheck the workspace, then implement.\n</plan>"), reply("Implementation with carried history.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "/plan plan the task"), ("key", "enter"),
            ("wait", "Plan ready", 5), ("idle", 0.2), ("key", "up"), ("key", "up"), ("key", "enter"),
            ("wait", "Implementation with carried history.", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "Plan chooser translates Keep into SetPlan(false) and one literal implementation message"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-plan-fresh": {
        "script": [reply("<plan>\nCheck the workspace, then implement.\n</plan>"), reply("Implementation in the replacement opening.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "/plan plan the task"), ("key", "enter"),
            ("wait", "Plan ready", 5), ("idle", 0.2), ("key", "up"), ("key", "enter"),
            ("wait", "Implementation in the replacement opening.", 5),
            ("expect", "all_lines", ["fresh session; implementing plan", "Implementation in the replacement opening."]),
            ("wait_regex", "^fresh session; implementing plan$", 2),
            ("wait_status", "scripted / low", 5),
            ("show", "Plan chooser Fresh uses an API replacement before the literal plan implementation message"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-shell-long-partial-line": {
        "script": [reply("Ordinary turn after bounded shell display.")],
        "size": (24, 96),
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "!printf '%04096d' 0; sleep 2; printf '%s%s\\n' LONG- DONE"), ("key", "enter"),
            ("wait", "⟪shell line continues⟫", 1.5),
            ("expect", "screen_lacks", "LONG-DONE"),
            ("show", "Newline-free shell output is visibly wrapped before completion, without growing the region's pending line"),
            ("wait", "LONG-DONE", 5), ("wait", "added to the conversation", 5),
            ("type", "ordinary after long output"), ("key", "enter"),
            ("wait", "Ordinary turn after bounded shell display.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-manual-compaction-audit": {
        "api_compact": "audit",
        "size": (28, 110),
        "steps": [
            ("wait_status", "gpt-6.1-sol / medium", 5),
            ("type", "source for audit"), ("key", "enter"),
            ("wait", "API source reply.", 5),
            ("type", "/compact -v"), ("key", "enter"),
            ("wait", "compacted:", 5), ("wait", "API retained summary.", 5),
            ("type", "/trace"), ("key", "enter"),
            ("wait", "events.jsonl", 5),
            ("show", "Manual compaction publishes its own completed operation trace before the next ordinary turn"),
            ("type", "ordinary after audited summary"), ("key", "enter"),
            ("wait", "API ordinary reply.", 5),
            ("wait_status", "gpt-6.1-sol / medium", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "chat-api-shell-utf8-split": {
        "script": [reply("Ordinary turn after split shell bytes.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "!printf '\\303'; sleep 0.1; printf '\\251\\033tail'"), ("key", "enter"),
            ("wait", "added to the conversation", 5),
            ("expect", "screen_has", "é\\x1btail"),
            ("show", "Live shell events join split UTF-8 and sanitize controls without changing retained capture"),
            ("type", "ordinary task"), ("key", "enter"),
            ("wait", "Ordinary turn after split shell bytes.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "run-api-completion": {
        "run_prompt": "Exercise the Session API owner.",
        "script": [tool("Reading through the owner.", "read", "list_files", {"path": "."}),
                   reply("API run reply.")],
        "size": (24, 100),
        "steps": [
            ("exit", 0, "API run reply.", 5),
            ("show", "Session API run publishes its reply and exits cleanly"),
        ],
    },
    "run-api-cancellation": {
        "run_prompt": "Exercise targeted run cancellation.",
        "script": [tool("Waiting for cancellation.", "sleep", "exec",
                        {"argv": ["sleep", "30"], "cwd": "."}), reply("unused")],
        "size": (24, 100),
        "steps": [
            ("wait", "Waiting for cancellation.", 5),
            ("idle", 0.1),
            ("key", "ctrl-c"),
            ("exit", 1, "cancelled", 5),
            ("show", "Ctrl-C reaches the API-owned Run and preserves cancellation status"),
        ],
    },
    "chatgpt-login-cancel": {
        "login": True,
        "size": (24, 110),
        "steps": [
            ("wait", "Waiting for approval (Ctrl-C cancels)", 5),
            ("wait", "paste the final", 5),
            ("wait", "ssh -L", 5),
            ("show", "Offline login waiting with paste and SSH options"),
            ("idle", 0.2),
            ("key", "ctrl-c"),
            ("exit", 2, "ChatGPT sign-in cancelled or timed out", 5),
            ("show", "Login cancelled cleanly through the real terminal"),
        ],
    },
    "chatgpt-login-invalid-paste-cancel": {
        "login": True,
        "size": (24, 110),
        "steps": [
            ("wait", "Waiting for approval (Ctrl-C cancels)", 5),
            ("type", "not-a-callback"), ("key", "enter"),
            ("wait", "Invalid callback:", 5),
            ("wait", "Still waiting for approval", 5),
            ("idle", 0.2),
            ("show", "Invalid paste leaves offline login waiting for retry or cancellation"),
            ("key", "ctrl-c"),
            ("exit", 2, "ChatGPT sign-in cancelled or timed out", 5),
            ("show", "Invalid paste followed by clean Ctrl-C cancellation"),
        ],
    },
    "image-oriented-preview": {
        "chatgpt": True,
        "image_tools": True,
        "image_orientation": True,
        "size": (24, 110),
        "steps": [
            ("wait_status", "gpt-6-luna / medium", 5),
            ("type", "inspect the rotated image"), ("key", "enter"),
            ("wait", "Image input received; please configure OPENAI_API_KEY for generation.", 10),
            ("show", "An oriented preview is not reported as resized"),
            ("expect", "raw_has", "3 × 2"),
            ("expect", "raw_lacks", "preview resized"),
        ],
    },
    "image-view-and-missing-key": {
        "chatgpt": True,
        "image_tools": True,
        "size": (24, 110),
        "steps": [
            ("wait_status", "gpt-6-luna / medium", 5),
            ("type", "inspect an image and generate a revision"), ("key", "enter"),
            ("wait", "Image input received; please configure OPENAI_API_KEY for generation.", 10),
            ("wait_status", "gpt-6-luna / medium", 5),
            ("show", "Image viewing succeeds and missing generation credentials do not block chat"),
            ("expect", "raw_has", "view_image"),
            ("expect", "raw_has", "1 × 1"),
            ("expect", "raw_has", "credentials_required"),
            ("expect", "screen_lacks", "(blocked)"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "default-model": {
        "chatgpt": True,
        "default_model": True,
        "size": (24, 110),
        "steps": [
            ("wait_status", "gpt-6.2-sol / high", 5),
            ("show", "Default model and high effort at startup"),
            ("type", "hello"), ("key", "enter"),
            ("wait", "ChatGPT reply.", 5),
            ("wait_status", "gpt-6.2-sol / high", 5),
            ("show", "Default model remains high after a request with GC enabled"),
            ("type", "/model 2 fresh"), ("key", "enter"),
            ("wait", "switched to gpt-6.1-terra", 5),
            ("wait_status", "gpt-6.1-terra", 5),
            ("show", "Terra selected by its catalog position"),
            ("type", "/model 1 fresh"), ("key", "enter"),
            ("wait", "switched to gpt-6-luna", 5),
            ("wait_status", "gpt-6-luna / medium", 5),
            ("show", "GPT-6 Luna selected with its medium default"),
            ("expect", "status_row_last"),
        ],
    },
    "model-picker": {
        "chatgpt": True,
        "default_model": True,
        "size": (24, 110),
        "steps": [
            ("wait_status", "gpt-6.2-sol / high", 5),
            ("type", "/model"), ("key", "enter"),
            ("wait", "gpt-6.1-terra", 5),
            ("show", "Model picker after removing GPT 5.6"),
            ("expect", "screen_has", "1  gpt-6-luna"),
            ("expect", "screen_has", "2  gpt-6.1-terra"),
            ("expect", "screen_has", "3  gpt-6.1-sol"),
            ("expect", "screen_has", "4  gpt-6-astra"),
            ("expect", "screen_has", "5  gpt-6-sol"),
            ("expect", "screen_has", "6  claude-haiku-5-5"),
            ("expect", "screen_has", "7  claude-sonnet-5-5"),
            ("expect", "screen_has", "8  claude-opus-5-5"),
            ("expect", "screen_has", "❯ 9  gpt-6.2-sol"),
            ("expect", "screen_has", "12  gpt-6.2-astra"),
            ("expect", "screen_has", "13  gpt-6.3-astra"),
            ("expect", "screen_has", "14  claude-fable-5-2"),
            ("expect", "screen_has", "15  claude-opus-5-6"),
            ("expect", "screen_has", "16  claude-sonnet-5-6"),
            ("expect", "screen_lacks", "gpt-5.6"),
            ("expect", "screen_lacks", "claude-haiku-4-5"),
            ("expect", "screen_lacks", "effort unverified"),
            ("expect", "screen_lacks", "window unverified"),
            ("type", "2"), ("key", "enter"),
            ("wait", "switched to gpt-6.1-terra", 5),
            ("wait_status", "gpt-6.1-terra", 5),
            ("show", "Model picker numeric selection"),
        ],
    },
    "sol-6-2-model": {
        "chatgpt": True,
        "size": (30, 110),
        "steps": [
            ("wait_status", "gpt-6-luna / medium", 5),
            ("type", "/model"), ("key", "enter"),
            ("wait", "9  gpt-6.2-sol", 5),
            ("type", "9"), ("key", "enter"),
            ("wait_status", "gpt-6.2-sol / high", 5),
            ("show", "6.2 Sol selected by number with high effort"),
            ("type", "hello"), ("key", "enter"),
            ("wait", "ChatGPT reply.", 5),
            ("wait_status", "gpt-6.2-sol / high", 5),
            ("type", "/effort"), ("key", "enter"),
            ("wait", "5  max", 5),
            ("show", "6.2 Sol offers low, medium, high, xhigh and max"),
            ("type", "5"), ("key", "enter"),
            ("wait_status", "gpt-6.2-sol / max", 5),
            ("type", "again"), ("key", "enter"),
            ("wait", "Next ChatGPT turn.", 5),
            ("wait_status", "gpt-6.2-sol / max", 5),
            ("show", "6.2 Sol follow-up request uses max effort"),
            ("type", "/model 1"), ("key", "enter"),
            ("wait_status", "gpt-6-luna / medium", 5),
            ("type", "/model gpt-6.2-sol"), ("key", "enter"),
            ("wait_status", "gpt-6.2-sol / high", 5),
            ("show", "6.2 Sol name selection retains history and restores high effort"),
            ("expect", "status_row_last"),
        ],
    },
    "astra-6-2-model": {
        "chatgpt": True,
        "size": (30, 110),
        "steps": [
            ("wait_status", "gpt-6-luna / medium", 5),
            ("type", "/model 12"), ("key", "enter"),
            ("wait_status", "gpt-6.2-astra / medium", 5),
            ("show", "6.2 Astra selected by number with medium effort"),
            ("type", "hello"), ("key", "enter"),
            ("wait", "ChatGPT reply.", 5),
            ("wait_status", "gpt-6.2-astra / medium", 5),
            ("type", "/effort"), ("key", "enter"),
            ("wait", "5  max", 5),
            ("expect", "screen_has", "❯ 2  medium"),
            ("expect", "screen_lacks", "none"),
            ("show", "6.2 Astra offers low through max, defaulting to medium"),
            ("type", "5"), ("key", "enter"),
            ("wait_status", "gpt-6.2-astra / max", 5),
            ("type", "again"), ("key", "enter"),
            ("wait", "Next ChatGPT turn.", 5),
            ("wait_status", "gpt-6.2-astra / max", 5),
            ("show", "6.2 Astra follow-up request uses max effort"),
            ("type", "/model 1"), ("key", "enter"),
            ("wait_status", "gpt-6-luna / medium", 5),
            ("type", "/model gpt-6.2-astra"), ("key", "enter"),
            ("wait_status", "gpt-6.2-astra / medium", 5),
            ("show", "6.2 Astra name selection retains history and restores medium effort"),
            ("expect", "status_row_last"),
        ],
    },
    "astra-model": {
        "chatgpt": True,
        "size": (30, 110),
        "steps": [
            ("wait_status", "gpt-6-luna / medium", 5),
            ("type", "/model"), ("key", "enter"),
            ("wait", "4  gpt-6-astra", 5),
            ("show", "Astra listed with the other OpenAI models"),
            ("type", "4"), ("key", "enter"),
            ("wait_status", "gpt-6-astra / low", 5),
            ("type", "hello"), ("key", "enter"),
            ("wait", "ChatGPT reply.", 5),
            ("wait_status", "gpt-6-astra / low", 5),
            ("type", "/effort"), ("key", "enter"),
            ("wait", "5  max", 5),
            ("show", "Astra offers low through max effort"),
            ("type", "5"), ("key", "enter"),
            ("wait_status", "gpt-6-astra / max", 5),
            ("type", "again"), ("key", "enter"),
            ("wait", "Next ChatGPT turn.", 5),
            ("wait_status", "gpt-6-astra / max", 5),
            ("show", "Astra follow-up request uses the selected max effort"),
            ("type", "/model 1"), ("key", "enter"),
            ("wait_status", "gpt-6-luna / medium", 5),
            ("type", "/model gpt-6-astra"), ("key", "enter"),
            ("wait_status", "gpt-6-astra / low", 5),
            ("show", "Astra name selection carries history and restores its default effort"),
            ("expect", "status_row_last"),
        ],
    },
    "chatgpt-plan": {
        "chatgpt": True,
        "size": (30, 110),
        "steps": [
            ("wait", "ChatGPT plan", 5),
            ("wait_status", "ChatGPT plan", 5),
            ("show", "ChatGPT plan header and prompt status"),
            ("expect", "status_row_last"),
            ("type", "hello"), ("key", "enter"),
            ("wait", "ChatGPT reply.", 5),
            ("wait_status", "ChatGPT plan", 5),
            ("type", "again"), ("key", "enter"),
            ("wait", "Next ChatGPT turn.", 5),
            ("wait_status", "ChatGPT plan", 5),
            ("type", "/status"), ("key", "enter"),
            ("wait", "model      gpt-6-luna (openai · ChatGPT plan)", 5),
            ("wait_status", "ChatGPT plan", 5),
            ("idle", 0.1),
            ("show", "ChatGPT reply, next turn and status after fake-server requests"),
            ("expect", "status_row_last"),
        ],
    },
    "context-window-override": {
        "chatgpt": True,
        "size": (30, 140),
        "context_window": 70000,
        "steps": [
            ("wait_status", "window 70k override", 5),
            ("show", "Testing window cap visible in terminal status"),
            ("expect", "status_row_last"),
            ("type", "hello"), ("key", "enter"),
            ("wait", "ChatGPT reply.", 5),
            ("wait_status", "window 70k override", 5),
            ("type", "/status"), ("key", "enter"),
            ("wait", "70k window", 5),
            ("wait_status", "window 70k override", 5),
            ("show", "Next request and status use the testing window"),
            ("expect", "status_row_last"),
        ],
    },
    "context-status": {
        "chatgpt": True,
        "context_status": True,
        "context_window": 100000,
        "size": (24, 120),
        "steps": [
            ("idle", 0.5), ("type", "inspect twice"), ("key", "enter"),
            ("wait_status", "12% of context", 5),
            ("show", "12% while the second request is in flight"),
            ("expect", "screen_lacks", "Status turn complete."),
            ("release", "advance"),
            ("wait_status", "42% of context", 5),
            ("show", "42% while the third request is in flight"),
            ("expect", "screen_lacks", "Status turn complete."),
            ("release", "finish"),
            ("wait", "Status turn complete.", 5),
            ("wait_status", "gpt-6-luna / medium", 5),
            ("expect", "status_row_last"),
        ],
    },
    "context-gc": {
        "context_gc": True,
        "steps": [
            ("idle", 0.5), ("type", "inspect repeatedly"), ("key", "enter"),
            ("wait", "context GC: dropped 1 results", 15),
            ("wait", "GC turn complete.", 10),
            ("wait_status", "gpt-6.1-sol / high", 5),
            ("show", "lossless GC notice and restored prompt"),
            ("expect", "screen_has", "context GC: dropped 1 results"),
            ("expect", "status_row_last"),
            ("type", "next question"), ("key", "enter"),
            ("wait", "Next turn works.", 5),
            ("wait_status", "gpt-6.1-sol / high", 5),
            ("expect", "status_row_last"),
        ],
    },
    "review-command": {
        "script": [tool("Reviewing inline.", "review-read", "list_files", {"path": "."}),
                   reply("Review complete; zero review agents; inline verification."),
                   reply("Next ordinary turn works.")],
        "steps": [
            ("idle", 0.5), ("type", "/review nonsense"), ("key", "enter"),
            ("wait", "usage: /review [low|medium|high|max]", 5),
            ("type", "/rev\t"), ("type", "high"), ("key", "enter"),
            ("wait", "Review complete; zero review agents", 8),
            ("wait_status", "scripted", 5),
            ("show", "review command completion, real tool loop and prompt recovery"),
            ("expect", "screen_has", "1 tool call"),
            ("expect", "all_lines", ["❯ /review high", "inline verification."]),
            ("expect", "status_row_last"),
            ("type", "next question"), ("key", "enter"),
            ("wait", "Next ordinary turn works.", 5),
            ("wait_status", "scripted", 5),
            ("expect", "status_row_last"),
        ],
    },
    "batch-read-partial": {
        "file_diffs": True,
        "size": (24, 100),
        "script": [tool("", "batch-read", "read_file", {"paths": ["alpha.txt", "beta.txt", "missing.txt"]}), reply("Read complete.")],
        "steps": [
            ("wait_status", "scripted", 5),
            ("type", "read the batch"), ("key", "enter"),
            ("wait", "Read complete.", 8),
            ("show", "A partially failed batch read is visible in chat"),
            ("expect", "all_lines", ["read_file", "1 failed", "Read complete."]),
        ],
    },
    "file-diffs": {
        "file_diffs": True,
        "size": (48, 110),
        "script": [
            tool("Inspecting both files.", "read-alpha", "read_file", {"path": "alpha.txt"}),
            tool("", "read-beta", "read_file", {"path": "beta.txt"}),
            tool("", "single", "edit_file", {"path": "alpha.txt", "old_text": "old", "new_text": "new"}),
            tool("", "multi", "edit_file", {"path": "alpha.txt", "edits": [
                {"old_text": "header", "new_text": "HEADER"}, {"old_text": "tail", "new_text": "TAIL"}]}),
            tool("", "overwrite", "write_file", {"path": "beta.txt", "content": "replacement\nmore\n"}),
            tool("", "create", "write_file", {"path": "gamma.txt", "content": "".join(f"new line {n}\n" for n in range(1, 21))}),
            reply("File changes complete."), reply("Next turn without edits."),
        ],
        "steps": [
            ("wait_status", "scripted", 5),
            ("type", "change the files"), ("key", "enter"),
            ("wait", "File changes complete.", 8),
            ("wait_status", "scripted", 5),
            ("show", "Numbered single-edit, multi-edit, overwrite and new-file previews"),
            ("expect", "all_lines", ["@@ -1,4 +1,4 @@", "- old", "+ new", "+ HEADER", "+ TAIL", "- first", "+ replacement", "more lines", "3 files changed · +25 −5"]),
            ("type", "/diff"), ("key", "enter"),
            ("wait", "+ new line 20", 5),
            ("show", "Full last-turn diff includes both edited files and the uncapped new file"),
            ("expect", "all_lines", ["alpha.txt", "beta.txt", "gamma.txt", "+ new line 20"]),
            ("expect", "file_diff_style"),
            ("wait_status", "scripted", 5),
            ("expect", "status_row_last"),
            ("type", "next turn"), ("key", "enter"),
            ("wait", "Next turn without edits.", 5),
            ("wait_status", "scripted", 5),
            ("type", "/diff"), ("key", "enter"),
            ("wait", "No file changes in the last turn.", 5),
            ("wait_status", "scripted", 5),
            ("expect", "status_row_last"),
        ],
    },
    "file-diffs-line-endings-and-deletions": {
        "size": (48, 110),
        "script": [
            tool("", "crlf", "write_file", {"path": "crlf.txt", "content": "same\r\n"}),
            tool("", "child-a", "write_file", {"path": "deleted/a.txt", "content": "child a\n"}),
            tool("", "child-b", "write_file", {"path": "deleted/b.txt", "content": "child b\n"}),
            reply("Diff fixtures ready."),
            tool("", "normalize", "edit_file", {"path": "crlf.txt", "old_text": "same\r\n", "new_text": "same\n"}),
            tool("", "delete", "delete_file", {"path": "deleted", "recursive": True}),
            reply("Line endings and deletions complete."),
        ],
        "steps": [
            ("wait_status", "scripted", 5),
            ("type", "prepare fixtures"), ("key", "enter"),
            ("wait", "Diff fixtures ready.", 8),
            ("wait_status", "scripted", 5),
            ("type", "normalize and remove fixtures"), ("key", "enter"),
            ("wait", "Line endings and deletions complete.", 8),
            ("wait_status", "scripted", 5),
            ("show", "CRLF-only changes expose the carriage return; recursive deletions name both children"),
            ("expect", "all_lines", ["- same\\x0d", "+ same", "- child a", "- child b", "3 files changed · +1 −3"]),
            ("expect", "all_count", "deleted/a.txt", 2),
            ("expect", "all_count", "deleted/b.txt", 2),
            ("type", "/diff"), ("key", "enter"),
            ("wait_check", "all_count", "- child a", 2),
            ("wait_status", "scripted", 5),
            ("show", "The next /diff retains the line-ending change and both deleted files"),
            ("expect", "all_count", "- same\\x0d", 2),
            ("expect", "all_count", "- child a", 2),
            ("expect", "all_count", "- child b", 2),
            ("expect", "file_diff_style"),
            ("expect", "status_row_last"),
        ],
    },
    "agents-live-wait": {
        "agents": True,
        "agents_progress": True,
        "steps": [
            ("idle", 0.5), ("type", "delegate research"), ("key", "enter"),
            ("wait", "waiting on t1 research (step 1)", 8),
            ("wait", "t1 research · thinking ·", 8),
            ("show", "One running agent with its current model phase"),
            ("expect", "all_lines", ['spawn (read) research: "research task"']),
            ("release", "advance"),
            ("wait", "waiting on t1 research (step 3)", 8),
            ("wait_status", "2 agents", 8),
            ("wait_regex", r"waiting on t1 research \(step 3\) · [0-9]+(?:\.[0-9]+s|m[0-9]+s)", 8),
            ("wait", "t1 research · wait ·", 8),
            ("wait", "t2 nested · thinking ·", 8),
            ("show", "Live rows change to wait and nested thinking, with elapsed clocks"),
            ("expect", "screen_has", "2 agents"),
            ("expect", "screen_has", "t1 research · wait ·"),
            ("expect", "screen_has", "t2 nested · thinking ·"),
            ("resize", 12, 64),
            ("wait_check", "resize_painted"),
            ("wait", "t2 nested · thinking ·", 5),
            ("wait_status", "2 agents", 5),
            ("expect", "status_row_last"),
            ("show", "Live agent rows fit a shorter terminal without displacing input"),
            ("resize", 24, 80),
            ("wait_check", "resize_painted"),
            ("wait", "t2 nested · thinking ·", 5),
            ("release", "finish"),
            ("wait", "t1 research finished", 8),
            ("wait", "tree 105 tokens", 8),
            ("wait", "1 agent check", 8),
            ("wait_status", "gpt-6.1-sol / high", 8),
            ("show", "one agent completion notice and readable rows"),
            ("expect", "all_lines", ['t1 research finished · completed', 'Checks complete.', '1 agent check']),
            ("expect", "all_count", "t1 research finished", 1),
            ("expect", "screen_lacks", "t1 research ·"),
            ("expect", "screen_lacks", "t2 nested ·"),
            ("expect", "all_lack", ["t1 research · thinking ·", "t1 research · wait ·", "t2 nested · thinking ·"]),
            ("expect", "all_lack", ["✓ wait", "✓ dismiss", "t2 nested finished", "PRIVATE CHILD REPLY", "results delivered", "map[", "ids=[", "context="]),
            ("expect", "status_row_last"),
        ],
    },
    "agents-during-parent-exec": {
        "agents": True, "agents_tool": True, "queue_gate": True, "recap": False,
        "steps": [
            ("wait_status", "gpt-6.1-sol", 8),
            ("type", "delegate while running a parent tool"), ("key", "enter"),
            ("wait", "QUEUE gate ready", 8),
            ("wait_regex", r"t1 long-worker-.*… · thinking · [0-9]+s", 8),
            ("show", "Long agent label preserves live activity while the parent exec is held"),
            ("release", "advance"),
            ("wait_regex", r"t1 long-worker-.* · exec · [1-9][0-9]*s", 8),
            ("resize", 12, 36), ("wait_check", "resize_painted"),
            ("wait_regex", r"t1 long-worker-.*… · exec · [0-9]+s", 5),
            ("type", "draft stays"),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "screen_has", "draft stays"),
            ("expect", "status_row_last"),
            ("show", "Narrow resize retains the child tool, clock and editable draft"),
            ("release_file", "child-finish"),
            ("wait", "↳ t1 long-worker-", 8),
            ("wait_absent", " · exec · ", 5),
            ("expect", "screen_has", "QUEUE gate ready"),
            ("expect", "screen_has", "draft stays"),
            ("expect", "agent_notice_once"),
            ("expect", "all_lack", ["PRIVATE CHILD EXEC", "PRIVATE CHILD REPLY", "Parent tool completed."]),
            ("show", "Child completion arrives once before the parent exec is released"),
            ("resize", 24, 80), ("wait_check", "resize_painted"),
            ("release_file", "queue-finish"),
            ("wait", "Parent tool completed.", 8),
            ("wait_status", "gpt-6.1-sol", 8),
            ("key", "ctrl-u"), ("type", "next turn"), ("key", "enter"),
            ("wait", "Next turn works.", 8),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "agent_notice_once"),
            ("expect", "status_row_last"),
        ],
    },
    "agents-run-notice-width": {
        "agents": True, "agents_tool": True, "queue_gate": True,
        "size": (24, 40), "run_prompt": "delegate while running a parent tool",
        "steps": [
            ("wait_check", "fixture_started", "queue-started"),
            ("release", "advance"),
            ("wait_check", "fixture_started", "child-started"),
            ("release_file", "child-finish"),
            ("wait", "↳ t1 long-worker-", 8),
            ("expect", "agent_notice_width"),
            ("show", "Run mode also bounds the completion notice on a narrow terminal"),
            ("release_file", "queue-finish"),
            ("exit", 0, "Parent tool completed.", 8),
        ],
    },
    "agents-write-recap": {
        "agents": True,
        "agents_write": True,
        "steps": [
            ("idle", 0.5), ("type", "delegate a file change"), ("key", "enter"),
            ("wait", "writer: 1 file changed", 8),
            ("wait_status", "gpt-6.1-sol / high", 8),
            ("show", "writing agent effects in the root recap"),
            ("expect", "screen_has", "Agent changed a file."),
            ("expect", "screen_has", "writer: 1 file changed"),
            ("expect", "screen_has", "Checks complete."),
            ("expect", "screen_has", "1 file changed · +1 −0"),
            ("expect", "all_lack", ["✓ wait", "✓ dismiss", "agent t1: create"]),
            ("type", "/diff"), ("key", "enter"),
            ("wait", "+ written by an agent", 5),
            ("show", "The last-turn diff also includes private child file-tool publications"),
            ("expect", "screen_has", "agent.txt"),
            ("expect", "all_lack", ["PRIVATE CHILD REPLY", "results delivered", "map[", "ids=[", "context="]),
            ("wait_status", "gpt-6.1-sol / high", 5),
            ("expect", "status_row_last"),
        ],
    },
    "agents-task-retirement": {
        "agents": True,
        "agents_retirement": True,
        "steps": [
            ("idle", 0.5), ("type", "delegate a temporary task"), ("key", "enter"),
            ("wait", "Named task retired after delivery.", 8),
            ("wait_status", "gpt-6.1-sol / high", 8),
            ("show", "named task retires instead of retaining a teammate Session"),
            ("expect", "screen_has", "Named task retired after delivery."),
            ("expect", "all_lack", ["PRIVATE CHILD REPLY", "results delivered", "map[", "ids=[", "context="]),
            ("expect", "status_row_last"),
        ],
    },
    "agents-tree-cost": {
        "agents": True,
        "steps": [
            ("idle", 0.5), ("type", "delegate two tasks"), ("key", "enter"),
            ("wait", "tree 75 tokens", 8),
            ("wait_status", "gpt-6.1-sol / high", 8),
            ("show", "parallel agents and tree token cost"),
            ("expect", "screen_has", "tree 75 tokens"),
            ("expect", "all_lack", ["t2  finished", "1 steps", "✓ wait", "✓ dismiss"]),
            ("expect", "all_lack", ["PRIVATE CHILD REPLY", "results delivered", "map[", "ids=[", "context="]),
            ("expect", "status_row_last"),
            ("type", "ask my tests agent again"), ("key", "enter"),
            ("wait", "tree 60 tokens", 8),
            ("wait_status", "gpt-6.1-sol / high", 8),
            ("show", "teammate reused in another chat turn"),
            ("expect", "screen_has", "tree 60 tokens"),
            ("expect", "status_row_last"),
        ],
    },
    "exec-timeout-continues": {
        "script": [tool("Running a slow check.", "slow", "exec",
                        {"argv": ["sleep", "30"], "cwd": ".", "timeout_ms": 1000}),
                   reply("I saw the exec timeout; I can inspect before retrying.")],
        "steps": [
            ("idle", 0.5),
            ("type", "run the check"),
            ("key", "enter"),
            ("wait", "I saw the exec timeout", 20),
            ("wait_status", "scripted / low", 8),
            ("show", "model continued after exec timed out"),
            ("expect", "screen_has", "timed out after"),
            ("expect", "screen_lacks", "session blocked:"),
            ("expect", "status_row_last"),
        ],
    },
    "exec-timeout-stalled-pty": {
        "stalled_exec": True,
        "size": (28, 120),
        "script": [tool("Checking a stalled terminal.", "stalled", "exec",
                        {"argv": ["python3", "tty-tail.py", "stalled"], "cwd": ".", "timeout_ms": 10000}),
                   reply("Timeout returned after terminal recovery."), reply("Next turn after stalled terminal.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "run with a stalled terminal"), ("key", "enter"),
            ("wait_regex", "^ +STALLED output [0-9]", 5),
            ("show", "Noisy exec starts before the PTY reader stalls"),
            ("stall_exec_timeout",),
            ("wait", "Timeout returned after terminal recovery.", 5),
            ("wait_status", "scripted / low", 5), ("wait_absent", "⚗", 5),
            ("expect", "screen_has", "timed out after"),
            ("expect", "screen_has", "effects unknown"),
            ("expect", "screen_lacks", "STALLED output"),
            ("show", "Timeout recovery clears the transient tail and restores the prompt"),
            ("type", "inspect after the timeout"), ("key", "enter"),
            ("wait", "Next turn after stalled terminal.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "screen_lacks", "STALLED output"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "model-retry": {
        "retry": True,
        "steps": [
            ("idle", 0.5),
            ("type", "say hello"),
            ("key", "enter"),
            ("wait", "model attempt 1 failed", 5),
            ("wait_status", "gpt-6-luna / medium", 5),
            ("show", "waiting before the next model attempt"),
            ("expect", "status_row_last"),
            ("wait", "Hello after retry", 6),
            ("wait_status", "gpt-6-luna / medium", 6),
            ("show", "model reply after retry"),
            ("expect", "screen_has", "1 unreported retry"),
            ("expect", "status_row_last"),
        ],
    },
    "retired-auto-and-manual-controls": {
        "api_compact": "audit",
        "size": (24, 110),
        "steps": [
            ("wait_status", "gpt-6.1-sol / medium", 5),
            ("type", "/au"),
            ("wait_regex", "^❯ /au$", 5), ("expect", "no_suggestions"),
            ("type", "to on"), ("key", "enter"),
            ("wait", "/auto was removed; use /model and /effort to choose explicitly", 5),
            ("wait_status", "gpt-6.1-sol / medium", 5),
            ("type", "/model gpt-6.2-sol"), ("key", "enter"),
            ("wait_status", "gpt-6.2-sol / high", 5),
            ("type", "/effort low"), ("key", "enter"),
            ("wait_status", "gpt-6.2-sol / low", 5),
            ("paste", "/auto in old docs\nExplain what changed."), ("key", "enter"),
            ("wait", "API source reply.", 5),
            ("wait_check", "dispatched_prompts", ["/auto in old docs\nExplain what changed."]),
            ("wait_status", "gpt-6.2-sol / low", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
            ("show", "Retired /auto stays local; manual model and effort still drive an ordinary turn"),
        ],
    },
    "fresh-prompt": {
        "script": [reply("hi")],
        "steps": [
            ("idle", 1.0),
            ("show", "Restored flask welcome"),
            ("expect", "screen_has", "▝▙▄▄▄▄▄▄▄▄▄▟▘"),
            ("expect", "screen_has", "re:agent"),
            ("expect", "raw_has", "\x1b[38;5;99m"),
            ("expect", "region_after_output"),
            ("expect", "status_row_last"),
        ],
    },
    "wrap-and-edit": {
        "script": [reply("ok")],
        "steps": [
            ("idle", 1.0),
            ("type", "a long line of input that wraps past the eighty column edge of the screen and keeps going"),
            ("idle", 0.4),
            ("show", "wrapped input"),
            ("expect", "screen_has", "   keeps going"),
            ("key", "ctrl-u"),
            ("idle", 0.4),
            ("expect", "screen_lacks", "keeps going"),
        ],
    },
    "input-word-keys-and-multiline": {
        "script": [reply("Word keys accepted."), reply("Earlier line edited.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "alpha beta gamma"),
            ("key", "ctrl-left"), ("key", "ctrl-left"), ("key", "ctrl-right"),
            ("key", "alt-backspace"), ("key", "alt-d"),
            ("type", "xdelta"), ("key", "ctrl-left"), ("key", "ctrl-d"),
            ("key", "ctrl-e"), ("key", "alt-enter"), ("type", "second"),
            ("key", "ctrl-j"), ("type", "third"),
            ("wait_check", "input_rows", ["❯ alpha delta", "  second", "  third"]),
            ("show", "Word movement/deletion, nonempty Ctrl-D, Alt-Enter and Ctrl-J edit one message"),
            ("key", "enter"), ("wait", "Word keys accepted.", 5),
            ("wait_status", "scripted / low", 5),
            ("type", "first"), ("key", "ctrl-j"), ("type", "second"),
            ("key", "up"), ("type", " edited"),
            ("wait_check", "input_rows", ["❯ first edited", "  second"]),
            ("show", "Up edits the earlier physical row before submitting a two-line message"),
            ("key", "enter"), ("wait", "Earlier line edited.", 5),
            ("wait_status", "scripted / low", 5),
            ("wait_check", "dispatched_prompts", ["alpha delta\nsecond\nthird", "first edited\nsecond"]),
            ("expect", "status_row_last"),
        ],
    },
    "input-slash-suggestions": {
        "size": (28, 110),
        "script": [reply("Plain text still sends.")],
        "steps": [
            ("wait_status", "scripted / low", 5), ("type", "/co"),
            ("wait", "what the next request is made of, by size", 5),
            ("expect", "screen_has", "summarize and replace the conversation"),
            ("show", "Slash prefix lists /context and /compact with descriptions"),
            ("key", "down"), ("key", "tab"),
            ("wait_regex", "^❯ /compact$", 5),
            ("type", "focus"), ("wait_regex", "^❯ /compact focus$", 5),
            ("expect", "no_suggestions"),
            ("key", "ctrl-u"), ("type", "/co"), ("resize", 20, 72),
            ("wait_check", "rule_width", 72),
            ("wait", "what the next request", 5),
            ("show", "Command suggestions survive terminal resize"),
            ("key", "ctrl-u"), ("type", "ordinary /co text"),
            ("wait_regex", "^❯ ordinary /co text$", 5), ("expect", "no_suggestions"),
            ("key", "ctrl-u"), ("type", "/not-a-command"),
            ("wait_regex", "^❯ /not-a-command$", 5), ("expect", "no_suggestions"),
            ("key", "ctrl-u"), ("type", "/context extra"),
            ("wait_regex", "^❯ /context extra$", 5), ("expect", "no_suggestions"),
            ("key", "ctrl-u"), ("type", "/fa"), ("key", "tab"),
            ("type", "on"), ("key", "tab"), ("wait_regex", "^❯ /fast on$", 5),
            ("key", "ctrl-u"), ("type", "/fast of"), ("key", "tab"),
            ("wait_regex", "^❯ /fast off$", 5),
            ("key", "ctrl-u"), ("type", "ordinary follow-up"), ("key", "enter"),
            ("wait", "Plain text still sends.", 5),
            ("wait_status", "scripted / low", 5),
            ("wait_check", "dispatched_prompts", ["ordinary follow-up"]),
            ("expect", "status_row_last"),
        ],
    },
    "skills-slash-command": {
        "size": (28, 110),
        "skills": True,
        "script": [reply("Skill turn accepted.")],
        "steps": [
            ("wait_status", "scripted / low", 5), ("type", "/sk"),
            ("wait", "list skills; run one with /NAME", 5),
            ("key", "tab"), ("wait_regex", "^❯ /skills$", 5),
            ("key", "enter"), ("wait", "Deploy the app", 5),
            ("expect", "screen_has", "/deploy"),
            ("show", "/skills lists the workspace skill folder"),
            ("type", "/deploy staging"), ("key", "enter"),
            ("wait", "Skill turn accepted.", 5),
            ("wait_status", "scripted / low", 5),
            ("wait_check", "dispatched_prompt_has", "re:agent skill deploy\nSkill folder: "),
            ("expect", "dispatched_prompt_has", "\n\nDeploy staging carefully.\n"),
            ("show", "/deploy sends the skill body with its arguments"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "skills-manual-invocation": {
        "size": (28, 110),
        "skills": True,
        "manual_skill": True,
        "script": [reply("Manual skill accepted.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "/skills"), ("key", "enter"),
            ("wait", "(only you can run it)", 5),
            ("wait", "/reset picks up changes", 5),
            ("show", "/skills marks a user-only skill and explains the pinned list"),
            ("type", "/deploy staging"), ("key", "enter"),
            ("wait", "Manual skill accepted.", 5),
            ("wait_status", "scripted / low", 5),
            ("wait_check", "dispatched_prompt_has", "\n\nDeploy staging carefully.\n"),
            ("show", "A user-only skill still runs through /deploy"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "input-history-repeated": {
        "script": [reply("First accepted."), reply("Second accepted."), reply("Third accepted.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "repeat input"), ("key", "enter"), ("wait", "First accepted.", 5),
            ("type", "other input"), ("key", "enter"), ("wait", "Second accepted.", 5),
            ("type", "repeat input"), ("key", "enter"), ("wait", "Third accepted.", 5),
            ("wait_check", "input_history", ["repeat input", "other input", "repeat input"]),
            ("key", "ctrl-d"), ("exit", 0, "", 5), ("restart", "alias"),
            ("wait_status", "scripted / low", 5), ("key", "up"),
            ("wait_check", "input_rows", ["❯ repeat input"]),
            ("show", "The last repeated input remains available after restart"),
        ],
    },
    "input-history-restart": {
        "script": [reply("History turn accepted.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "history first"), ("key", "ctrl-j"), ("type", "history second"),
            ("key", "enter"), ("wait", "History turn accepted.", 5),
            ("wait_status", "scripted / low", 5),
            ("wait_check", "input_history", ["history first\nhistory second"]),
            ("key", "ctrl-d"), ("exit", 0, "", 5), ("restart", "alias"),
            ("wait_status", "scripted / low", 5), ("key", "up"),
            ("wait_check", "input_rows", ["❯ history first", "  history second"]),
            ("show", "A new process recalls the exact multiline input through a workspace alias"),
            ("key", "enter"), ("wait", "History turn accepted.", 5),
            ("wait_check", "dispatched_prompts", ["history first\nhistory second", "history first\nhistory second"]),
            ("wait_check", "input_history", ["history first\nhistory second"]),
        ],
    },
    "input-history-workspace-isolation": {
        "script": [reply("Workspace history accepted.")],
        "steps": [
            ("wait_status", "scripted / low", 5), ("type", "private to the first workspace"),
            ("key", "enter"), ("wait", "Workspace history accepted.", 5),
            ("wait_status", "scripted / low", 5),
            ("wait_check", "input_history", ["private to the first workspace"]),
            ("key", "ctrl-d"), ("exit", 0, "", 5), ("restart", "isolated"),
            ("wait_status", "scripted / low", 5), ("key", "up"),
            ("wait_check", "input_rows", ["❯ "]),
            ("type", "only in the second workspace"), ("key", "enter"),
            ("wait", "Workspace history accepted.", 5),
            ("wait_check", "input_history", ["only in the second workspace"]),
            ("wait_check", "dispatched_prompts", ["private to the first workspace", "only in the second workspace"]),
            ("show", "A second workspace with the same HOME has independent input history"),
        ],
    },
    "paste-controls-are-text": {
        "script": [reply("paste accepted")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("paste", "caféX\x7fZ\n\x1b[31mred\x1b[0m\x03end"),
            ("wait_check", "input_rows", ["❯ caféX\\x7fZ", "  \\x1b[31mred\\x1b[0m\\x03end"]),
            ("show", "Pasted control characters are shown safely rather than editing the draft"),
            ("key", "enter"), ("wait", "paste accepted", 5),
            ("wait_check", "dispatched_prompts", ["caféX\x7fZ\n\x1b[31mred\x1b[0m\x03end"]),
        ],
    },
    "paste-and-submit": {
        "script": [reply("got it")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("paste", "line one\nline two"),
            ("wait_check", "input_rows", ["❯ line one", "  line two"]),
            ("key", "enter"),
            ("wait", "got it", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "after a pasted two-line message"),
            ("expect", "screen_has", "❯ line one"),
            ("expect", "screen_has", "  line two"),
            ("expect", "submitted_unframed", ["❯ line one", "  line two"]),
            ("wait_check", "dispatched_prompts", ["line one\nline two"]),
            ("expect", "no_adjacent_rules"),
            ("expect", "status_row_last"),
        ],
    },
    "paste-no-argument-command": {
        "script": [reply("First turn kept."), reply("Pasted path accepted.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "remember previous work"), ("key", "enter"),
            ("wait", "First turn kept.", 5),
            ("paste", "/reset documentation\nPlease inspect src/naïve file.txt"),
            ("key", "enter"), ("wait", "Pasted path accepted.", 5),
            ("wait_check", "dispatched_prompts", ["remember previous work", "/reset documentation\nPlease inspect src/naïve file.txt"]),
            ("show", "A pasted path after /reset is a message, not a reset"),
        ],
    },
    "tool-turn": {
        "script": [dict(tool("Checking.", "c1", "echo", {"text": "ping"}),
                        usage={"known": True, "input_tokens": 12, "cached_input_tokens": 4, "output_tokens": 3}),
                   dict(reply("Done: ping."),
                        usage={"known": True, "input_tokens": 8, "cached_input_tokens": 2, "output_tokens": 7})],
        "steps": [
            ("idle", 1.0),
            ("type", "run the tool"),
            ("key", "enter"),
            ("wait", "Done: ping.", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "after a turn with a tool call"),
            ("expect", "screen_has", "echo"),
            ("expect", "quiet_summary"),
            ("expect", "submitted_unframed", ["❯ run the tool"]),
            ("expect", "no_adjacent_rules"),
            ("expect", "status_row_last"),
            ("type", "/status"), ("key", "enter"),
            ("wait", "20 in (6 cached) · 10 out", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "Full usage remains available in /status"),
            ("expect", "all_lines", ["session    1 turn · 20 in (6 cached) · 10 out",
                                      "last run   completed · 2 steps · 1 tool call · 20 in (6 cached) · 10 out"]),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    },
    "colour-palette": {
        "size": (32, 80),
        "script": [tool("", "palette-read", "read_file", {"path": "missing.txt"}),
                   tool("", "palette-write", "write_file", {"path": "palette.txt", "content": "palette sample\n"}),
                   tool("", "palette-exec", "exec", {"argv": ["printf", "palette command"], "cwd": "."}),
                   reply("## Palette sample\nReady for the next turn.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "Show the palette."), ("key", "enter"),
            ("wait", "Ready for the next turn.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "palette"),
            ("expect", "all_lines", ["❯ Show the palette.", "Ready for the next turn."]),
            ("show", "Shared palette: submitted message, heading, read/write/exec rows"),
            ("type", "next draft"), ("wait", "❯ next draft", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "markdown-progress": {
        "size": (32, 48),
        "script": [tool("## Progress check\n"
                        "I am checking the parser and its tests before making any changes to the display.\n\n"
                        "- Read **parser.go**\n- Inspect `display.go`\n\n"
                        "```go\nready := true\n```",
                        "progress-sleep", "exec", {"argv": ["sleep", "2"], "cwd": "."}),
                   tool("Next **check**.", "progress-list", "list_files", {"path": "."}),
                   reply("Finished **checking**.")],
        "steps": [
            ("idle", 1.0),
            ("show", "Compact welcome at 48 columns"),
            ("expect", "compact_welcome"),
            ("type", "check progress"),
            ("key", "enter"),
            ("wait", "ready := true", 5),
            ("type", "follow-up"),
            # Typed input echoes asynchronously; wait for it before capturing the screen.
            ("wait", "❯ follow-up", 5),
            ("show", "Markdown progress while the tool runs"),
            ("expect", "all_lines", ["Progress check", "I am checking the parser and its tests before",
                                     "making any changes to the display.", "• Read parser.go",
                                     "• Inspect display.go", "│ go", "│ ready := true"]),
            ("expect", "all_lack", ["## Progress check", "**parser.go**", "`display.go`", "```"]),
            ("expect", "screen_has", "❯ follow-up"),
            ("wait", "Finished checking.", 8),
            ("wait_status", "scripted / low", 5),
            ("show", "Progress, tools and final reply at 48 columns"),
            ("expect", "all_lines", ["Next check.", "Finished checking.", "2 tool calls · tokens unknown"]),
            ("expect", "all_lack", ["Next **check**.", "Finished **checking**."]),
            ("expect", "screen_has", "❯ follow-up"),
            ("expect", "region_after_output"),
            ("expect", "status_row_last"),
        ],
    },
    "long-reply-during-turn": {
        # Output written while a turn runs must arrive whole, even when the
        # pty's buffer fills. A command first, so the reply follows real work.
        "script": [tool("Working.", "s1", "exec", {"argv": ["sleep", "1"], "cwd": "."}), reply(LONG_REPLY)],
        "steps": [
            ("idle", 1.0),
            ("type", "start"),
            ("key", "enter"),
            ("wait", "reply line 40", 10),
            ("idle", 1.0),
            ("show", "after a 40-line reply"),
            ("expect", "all_lines", ["reply line %02d of a long answer" % i for i in range(1, 41)]),
        ],
    },
    "typeahead-queue-long-reply": {
        "script": [tool("Working.", "s1", "exec", {"argv": ["sleep", "2"], "cwd": "."}),
                   reply(LONG_REPLY), reply("queued reply arrived")],
        "steps": [
            ("idle", 1.0),
            ("type", "start"),
            ("key", "enter"),
            ("wait", "Working.", 5),
            ("type", "next question"),
            ("idle", 0.3),
            ("expect", "screen_has", "❯ next question"),
            ("key", "enter"),
            ("wait", "queued", 5),
            ("wait", "queued reply arrived", 10),
            ("wait_status", "scripted / low", 10),
            ("show", "after queued input and long reply"),
            ("expect", "all_lines", ["reply line %02d of a long answer" % i for i in range(1, 41)]),
            ("expect", "status_row_last"),
        ],
    },
    "typeahead-edit-queue-long-reply": {
        "queue_gate": True,
        "script": [tool("Holding the first turn.", "queue-gate", "exec",
                        {"argv": ["python3", "tty-tail.py", "queue"], "cwd": "."}),
                   reply(LONG_REPLY), reply("Only the edited queue arrived.")],
        "steps": [
            ("wait_status", "scripted / low", 5), ("type", "start queued edit"), ("key", "enter"),
            ("wait", "QUEUE gate ready", 5),
            ("type", "next first"), ("key", "ctrl-j"), ("type", "next second"),
            ("key", "enter"), ("wait", "queued", 5),
            ("key", "up"),
            ("wait_check", "input_rows", ["❯ next first", "  next second"]),
            ("type", " edited"), ("key", "enter"), ("wait", "queued", 5),
            ("key", "backspace"),
            ("wait_check", "input_rows", ["❯ next first", "  next second edited"]),
            ("type", "!"), ("key", "enter"), ("wait", "queued", 5),
            ("wait_check", "input_history", ["start queued edit"]),
            ("show", "Up and Backspace restore the queued message without moving or deleting its last character"),
            ("release_file", "queue-finish"),
            ("wait", "Only the edited queue arrived.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "all_lines", ["reply line %02d of a long answer" % i for i in range(1, 41)]),
            ("wait_check", "dispatched_prompts", ["start queued edit", "next first\nnext second edited!"]),
            ("wait_check", "input_history", ["start queued edit", "next first\nnext second edited!"]),
            ("show", "The long reply completes and dispatches only the final edited queued text"),
            ("expect", "status_row_last"),
        ],
    },
    "resize-during-turn": {
        "script": [tool("Working.", "s1", "exec", {"argv": ["sleep", "3"], "cwd": "."}), reply("finished after resize")],
        "steps": [
            ("idle", 1.0),
            ("type", "resize me"),
            ("key", "enter"),
            ("wait", "Working.", 5),
            ("resize", 24, 60),
            ("idle", 0.5),
            ("expect", "rule_width", 60),
            ("wait", "finished after resize", 8),
            ("wait_status", "scripted / low", 8),
            ("expect", "status_row_last"),
        ],
    },
    "edit-handoff": {
        "editor": "#!/bin/sh\nprintf 'message from the editor\n' > \"$1\"\n",
        "script": [reply("got the edited message")],
        "steps": [
            ("idle", 1.0),
            ("type", "/edit"),
            ("key", "enter"),
            ("wait", "got the edited message", 8),
            ("wait_status", "scripted / low", 8),
            ("show", "after /edit handed the tty back"),
            ("expect", "screen_has", "message from the editor"),
            ("expect", "screen_lacks", "^[["),
            ("expect", "status_row_last"),
        ],
    },
    "raw-mode-reentry": {
        "editor": "#!/bin/sh\nstty -a | grep -q -- '-icanon' && exit 3\nprintf 'terminal handoff\\n' > \"$1\"\n",
        "script": [reply("First handoff works."), reply("Second handoff works."), reply("Next turn works.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "/edit"), ("key", "enter"),
            ("wait", "First handoff works.", 5),
            ("wait_status", "scripted / low", 5),
            ("type", "/edit"), ("key", "enter"),
            ("wait", "Second handoff works.", 5),
            ("wait_status", "scripted / low", 5),
            ("type", "next turn"), ("key", "enter"),
            ("wait", "Next turn works.", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "Repeated raw-mode exit and re-entry preserve editor and next-turn input"),
            ("expect", "all_lines", ["First handoff works.", "Second handoff works.", "Next turn works."]),
            ("expect", "status_row_last"),
        ],
    },
    "edit-failed-draft": {
        "editor": "#!/bin/sh\nprintf 'saved draft\\n' > \"$1\"\nexit 7\n",
        "script": [reply("Next ordinary turn works.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "/edit"), ("key", "enter"),
            ("wait", "draft retained at", 5),
            ("show", "An editor failure reports the recovery path"),
            ("expect", "all_lines", ["command exited with status 7", "draft retained at"]),
            ("type", "next question"), ("key", "enter"),
            ("wait", "Next ordinary turn works.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "status_row_last"),
        ],
    },
    "edit-error-recovery": {
        "missing_editor": True,
        "script": [reply("Next ordinary turn works.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "/edit"), ("key", "enter"),
            ("wait", "error: run editor: path does not exist", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "owned editor error and restored prompt"),
            ("expect", "screen_has", "error: run editor: path does not exist"),
            ("expect", "region_after_output"),
            ("expect", "status_row_last"),
            ("type", "next question"), ("key", "enter"),
            ("wait", "Next ordinary turn works.", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "normal turn succeeds after the editor launch failure"),
            ("expect", "all_lines", ["error: run editor: path does not exist", "Next ordinary turn works.", "0 tool calls · tokens unknown"]),
            ("expect", "all_lack", ["fork/exec", "no such file or directory", "missing-editor", "^[["]),
            ("expect", "region_after_output"),
            ("expect", "status_row_last"),
        ],
    },
    "shared-shell-capture": {
        "script": [reply("Ordinary turn after the human shell.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "!printf merged; printf '%s' '-stderr' >&2; exit 7"), ("key", "enter"),
            ("wait", "exit 7 ·", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "shared runner preserves merged unterminated output and nonzero footer"),
            ("expect", "screen_has", "merged-stderr"),
            ("expect", "screen_has", "added to the conversation"),
            ("expect", "region_after_output"),
            ("expect", "status_row_last"),
            ("type", "continue"), ("key", "enter"),
            ("wait", "Ordinary turn after the human shell.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "region_after_output"),
            ("expect", "status_row_last"),
        ],
    },
    "interrupt-shell-command": {
        "script": [reply("Ordinary turn after explicit shell recovery.")],
        "steps": [
            ("idle", 1.0),
            ("type", "!sleep 5"),
            ("key", "enter"),
            ("idle", 0.8),
            ("key", "ctrl-c"),
            # The child may report "interrupted" or "killed by interrupt",
            # depending on whether it or re:agent sees Ctrl-C first.
            ("wait", "interrupt", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "Ctrl-C during a human shell blocks the API opening because effects are unknown"),
            ("expect", "screen_has", "effects unknown"),
            ("type", "must not continue"), ("key", "enter"),
            ("wait", "error: the last run ended with effect_unknown", 5),
            ("type", "/reset"), ("key", "enter"),
            ("wait", "fresh session; the conversation so far is no longer sent", 5),
            ("type", "explicit recovery"), ("key", "enter"),
            ("wait", "Ordinary turn after explicit shell recovery.", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "Explicit Reset replaces the blocked shell opening and accepts the next ordinary turn"),
            ("expect", "status_row_last"),
        ],
    },
    "interrupt-running-command": {
        "script": [tool("Sleeping.", "s1", "exec", {"argv": ["sleep", "30"], "cwd": "."}), reply("Follow-up after Ctrl-C.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "go"), ("key", "enter"),
            ("wait", "running sleep 30", 5),
            ("key", "ctrl-c"), ("wait", "cancelled", 5),
            ("wait_status", "scripted / low", 5),
            ("show", "Ctrl-C returns to an ordinary prompt without hiding unknown effects"),
            ("expect", "screen_has", "effects unknown"),
            ("expect", "screen_lacks", "(blocked) ❯"),
            ("type", "inspect before continuing"), ("key", "enter"),
            ("wait", "Follow-up after Ctrl-C.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "status_row_last"),
        ],
    },
    "escape-running-command": {
        "script": [tool("Sleeping.", "s1", "exec", {"argv": ["sleep", "30"], "cwd": "."}), reply("Follow-up after Esc.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "go"), ("key", "enter"),
            ("wait", "running sleep 30", 5),
            ("type", "discard this queued message"), ("key", "enter"),
            ("wait", "queued", 5), ("key", "esc"),
            ("wait", "cancelled", 5), ("wait_status", "scripted / low", 5),
            ("show", "Esc interrupts the Run and discards queued typeahead"),
            ("expect", "screen_has", "effects unknown"),
            ("expect", "screen_lacks", "(blocked) ❯"),
            ("expect", "screen_lacks", "Follow-up after Esc."),
            ("type", "inspect before continuing"), ("key", "enter"),
            ("wait", "Follow-up after Esc.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "status_row_last"),
        ],
    },
    "lively-indicator": {
        "live_stream": "openai", "agents": True,
        "size": (28, 100),
        "steps": [
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "hold the model open"), ("key", "enter"),
            ("wait", "Distilling thoughts…", 5),
            ("expect", "indicator", "Distilling thoughts…"),
            ("expect", "indicator_style"),
            ("show", "A bubble and flask sit above the input, with elapsed time and output estimate"),
            ("animate", 2),
            ("wait", "Attempting to turn tokens into gold…", 5),
            ("expect", "indicator", "Attempting to turn tokens into gold…"),
            ("type", "draft stays editable"),
            ("resize", 28, 80), ("wait_regex", "^─{80}$", 5),
            ("expect", "screen_has", "❯ draft stays editable"),
            ("show", "A held model rotates phrases and animates without losing the draft on resize"),
            ("release", "advance"),
            ("wait", "First live line.", 5),
            ("wait_regex", "^[·∘°]⚗ " + WRITING_PHRASE_PATTERN, 5),
            ("expect", "indicator", "writing"),
            ("show", "An alchemy writing phrase replaces thinking beside the flask during the held reply"),
            ("release", "finish"), ("wait", "Final tail.", 5),
            ("wait_status", "gpt-6.1-sol", 5), ("wait_absent", "⚗", 5),
            ("expect", "screen_lacks", "⚗"),
            ("expect", "screen_has", "❯ draft stays editable"),
            ("show", "Completion removes the indicator cleanly and retains the typed draft"),
            ("key", "enter"), ("wait", "Follow-up after stream.", 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "background-exec-idle-wake": {
        "queue_gate": True,
        "script": [tool("Starting the gated command.", "idle-job", "exec",
                        {"argv": ["python3", "tty-tail.py", "queue"], "cwd": ".", "background": True}),
                   reply("Launch turn finished."), reply("Awake after command completion."),
                   reply("Follow-up accepted.")],
        "steps": [
            ("wait_status", "scripted / low", 5), ("type", "launch job"), ("key", "enter"),
            ("wait_check", "fixture_started", "queue-started"), ("wait", "Launch turn finished.", 5),
            ("wait_status", "scripted / low", 5),
            ("type", "my next questio?"), ("key", "left"),
            ("wait_check", "input_rows", ["❯ my next questio?"]),
            ("expect", "all_lack", ["Awake after command completion."]),
            # Release out of band: no keypress can trigger the completion Run.
            ("release_file", "queue-finish"), ("wait", "Awake after command completion.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "input_rows", ["❯ my next questio?"]),
            ("show", "The idle completion wakes the model without submitting the draft"),
            ("type", "n"), ("key", "enter"), ("wait", "Follow-up accepted.", 5),
            ("wait_status", "scripted / low", 5),
            ("wait_check", "input_history", ["launch job", "my next question?"]),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    },
    "exec-output-tail": {
        "exec_tail": True,
        "size": (28, 100),
        "script": [tool("Checking incremental command output.", "tail", "exec",
                        {"argv": ["python3", "tty-tail.py", "first"],
                         "then": [["python3", "tty-tail.py", "second"]], "cwd": "."}),
                   reply("Tail command complete."), reply("Next turn after tail.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "run the incremental command"), ("key", "enter"),
            ("wait_regex", "^ +TAIL stdout 1$", 5),
            ("expect", "exec_tail", ["TAIL stdout 1"], "first"),
            ("release_file", "tail-partial"),
            ("wait_regex", "^ +TAIL stderr partial$", 5),
            ("expect", "exec_tail", ["TAIL stdout 1", "TAIL stderr partial"], "first"),
            ("show", "A running argv has an indented dim tail, including an unfinished stderr line"),
            ("release_file", "tail-lines"),
            ("wait_regex", "^ +TAIL stdout 3$", 5),
            ("expect", "screen_lacks", "TAIL stdout 7"),
            ("show", "The tail advances before the process has exited"),
            ("wait_regex", "^ +TAIL stdout 7 ", 5),
            ("expect", "exec_tail", ["TAIL stdout 3", "TAIL stdout 4", "TAIL stdout 5", "TAIL stdout 6", "TAIL stdout 7 "], "first"),
            ("expect", "screen_lacks", "TAIL stdout 1"),
            ("expect", "screen_lacks", "TAIL stderr partial"),
            ("expect", "screen_lacks", "HIDDEN-END"),
            ("expect", "raw_has", "\x1b[2mTAIL stdout"),
            ("type", "draft during exec"),
            ("resize", 28, 80), ("wait_regex", "^─{80}$", 5),
            ("expect", "screen_has", "❯ draft during exec"),
            ("expect", "screen_lacks", "HIDDEN-END"),
            ("show", "Only the last five width-truncated output lines remain above an editable resized prompt"),
            ("release_file", "tail-chain"),
            ("wait_regex", "^ +CHAIN fresh output$", 5),
            ("expect", "exec_tail", ["CHAIN fresh output"], "second"),
            ("expect", "screen_lacks", "TAIL stdout"),
            ("expect", "screen_lacks", "TAIL stderr"),
            ("expect", "fresh_exec_clock"),
            ("show", "The next chained argv starts a fresh tail and clock"),
            ("release_file", "tail-finish"), ("wait", "Tail command complete.", 5),
            ("wait_status", "scripted / low", 5), ("wait_absent", "⚗", 5),
            ("expect", "screen_lacks", "CHAIN fresh output"),
            ("expect", "screen_lacks", "⚗"),
            ("expect", "exec_result_row"),
            ("show", "Completion collapses the transient tail into the ordinary single result row"),
            ("key", "enter"), ("wait", "Next turn after tail.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "interrupt-exec-output-tail": {
        "exec_tail": True, "cancel_tail": True,
        "script": [tool("Waiting with output.", "tail-cancel", "exec",
                        {"argv": ["python3", "tty-tail.py", "cancel"], "cwd": "."}),
                   reply("Next turn after tail cancellation.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "run until interrupted"), ("key", "enter"),
            ("wait_regex", "^ +CANCEL transient output$", 5),
            ("expect", "exec_tail", ["CANCEL transient output"], "cancel"),
            ("type", "discard this tail draft"), ("key", "esc"),
            ("wait", "cancelled", 5), ("wait_status", "scripted / low", 5),
            ("wait_absent", "⚗", 5),
            ("expect", "screen_lacks", "CANCEL transient output"),
            ("expect", "screen_lacks", "⚗"),
            ("expect", "screen_lacks", "discard this tail draft"),
            ("expect", "screen_has", "effects unknown"),
            ("show", "Esc removes the tail and draft without hiding uncertain command effects"),
            ("type", "inspect after cancelling"), ("key", "enter"),
            ("wait", "Next turn after tail cancellation.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "live-openai-reply": {
        "live_stream": "openai", "agents": True,
        "steps": [
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "stream a reply"), ("key", "enter"),
            ("wait", "Distilling thoughts…", 5),
            ("show", "The stream is thinking, before any visible reply"),
            ("release", "advance"),
            ("wait", "First live line.", 5), ("wait_regex", "^[·∘°]⚗ " + WRITING_PHRASE_PATTERN, 5),
            ("expect", "screen_lacks", "Final tail."),
            ("show", "A completed reply line is visible while the response is still open"),
            ("release", "finish"), ("wait", "Final tail.", 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "line_count", "First live line.", 1),
            ("expect", "line_count", "Second live line.", 1),
            ("expect", "screen_lacks", "PRIVATE REASONING"),
            ("expect", "region_after_output"),
            ("type", "next turn"), ("key", "enter"),
            ("wait", "Follow-up after stream.", 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("show", "The accepted reply is not duplicated and the next turn works"),
            ("expect", "status_row_last"),
        ],
    },
    "markdown-replies": {
        "size": (32, 80), "live_stream": "openai", "agents": True, "markdown_stream": True,
        "steps": [
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "stream code and links"), ("key", "enter"),
            ("wait", "Distilling thoughts…", 5), ("release", "advance"),
            ("wait", "+new", 5),
            ("expect", "markdown_links"),
            ("show", "Code, links and an open diff block while the reply is still arriving"),
            ("type", "next draft"), ("wait", "❯ next draft", 5),
            ("resize", 32, 48), ("wait_check", "resize_painted"), ("wait", "+new", 5),
            ("expect", "markdown_links"),
            ("release", "finish"), ("wait", "Final tail.", 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "markdown_links"),
            ("expect", "line_count", "First live line.", 1),
            ("show", "Completed blocks and hyperlinks retain the editable draft"),
            ("key", "enter"), ("wait", "Follow-up after stream.", 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "live-gemini-reply": {
        "live_stream": "gemini", "gemini": True,
        "steps": [
            ("wait_status", "gemini-4-hydrogen", 5),
            ("type", "stream a reply"), ("key", "enter"),
            ("wait", "Distilling thoughts…", 5), ("release", "advance"),
            ("wait", "First live line.", 5), ("wait_regex", "^[·∘°]⚗ " + WRITING_PHRASE_PATTERN, 5),
            ("expect", "screen_lacks", "Final tail."),
            ("expect", "raw_lacks", "PRIVATE REASONING"),
            ("show", "Gemini text arrives before interaction.completed without exposing thoughts"),
            ("release", "finish"), ("wait", "Final tail.", 5),
            ("wait_status", "gemini-4-hydrogen", 5),
            ("expect", "line_count", "First live line.", 1),
            ("expect", "line_count", "Second live line.", 1),
            ("expect", "raw_lacks", "PRIVATE REASONING"),
            ("type", "next turn"), ("key", "enter"),
            ("wait", "Follow-up after stream.", 5),
            ("wait_status", "gemini-4-hydrogen", 5),
            ("show", "The accepted Gemini reply survives the next request without duplicate output"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "live-anthropic-reply": {
        "live_stream": "anthropic", "anthropic": True,
        "steps": [
            ("wait_status", "claude-haiku-5-5", 5),
            ("type", "stream a reply"), ("key", "enter"),
            ("wait", "Distilling thoughts…", 5), ("release", "advance"),
            ("wait", "First live line.", 5), ("wait_regex", "^[·∘°]⚗ " + WRITING_PHRASE_PATTERN, 5),
            ("expect", "screen_lacks", "Final tail."),
            ("show", "Anthropic text arrives before message_stop, without exposing thinking"),
            ("release", "finish"), ("wait", "Final tail.", 5),
            ("wait_status", "claude-haiku-5-5", 5),
            ("expect", "line_count", "First live line.", 1),
            ("expect", "line_count", "Second live line.", 1),
            ("expect", "screen_lacks", "PRIVATE REASONING"),
            ("type", "next turn"), ("key", "enter"),
            ("wait", "Follow-up after stream.", 5),
            ("wait_status", "claude-haiku-5-5", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "large-stream-preview": {
        "live_stream": "openai", "agents": True, "large_stream": True,
        "steps": [
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "stream a large reply"), ("key", "enter"),
            ("wait", "Distilling thoughts…", 5), ("release", "advance"),
            ("wait", "PREVIEW TAIL READY", 20),
            ("expect", "screen_lacks", "PREVIEW FIRST LINE"),
            ("expect", "screen_lacks", "UNFINISHED GIANT LINE"),
            ("type", "draft after a large preview"),
            ("wait", "❯ draft after a large preview", 2),
            ("resize", 24, 70), ("wait", "PREVIEW TAIL READY", 5),
            ("expect", "screen_has", "**PREVIEW TAIL READY**"),
            ("expect", "screen_has", "❯ draft after a large preview"),
            ("show", "A clipped code preview keeps draft input and resize responsive"),
            ("release", "finish"), ("wait", "Final tail.", 20),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "raw_has", "PREVIEW FIRST LINE"),
            ("key", "enter"), ("wait", "Follow-up after stream.", 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "interrupt-large-stream-preview": {
        "live_stream": "openai", "agents": True, "large_stream": True, "cancel_stream": True,
        "steps": [
            ("wait_status", "gpt-6.1-sol", 5),
            ("type", "stream a large reply"), ("key", "enter"),
            ("wait", "Distilling thoughts…", 5), ("release", "advance"),
            ("wait", "PREVIEW TAIL READY", 20),
            ("type", "discard this draft"), ("key", "esc"),
            ("wait", "cancelled", 3),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "screen_lacks", "PREVIEW TAIL READY"),
            ("expect", "screen_lacks", "(blocked) ❯"),
            ("show", "Esc interrupts a large speculative reply without retaining its text"),
            ("release", "finish"),
            ("type", "continue after the interrupted stream"), ("key", "enter"),
            ("wait", "Follow-up after stream.", 5),
            ("wait_status", "gpt-6.1-sol", 5),
            ("expect", "screen_lacks", "discard this draft"),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "file-tool-progress": {
        "slow_read": True,
        "script": [tool("Reading a dense file.", "read", "read_file", {"path": "dense.txt", "max_lines": 500000}),
                   tool("", "list", "list_files", {"path": "."}),
                   tool("", "search", "search_text", {"path": "dense.txt", "query": "needle"}),
                   reply("File exploration complete.")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "explore"), ("key", "enter"),
            ("wait", "reading dense.txt", 5),
            ("show", "Read progress is visible while the dense file result is assembled"),
            ("wait", "File exploration complete.", 15),
            ("wait_status", "scripted / low", 5),
            ("expect", "raw_has", "listing ."),
            ("expect", "raw_has", "searching"),
            ("expect", "screen_lacks", "reading dense.txt"),
            ("expect", "screen_lacks", "listing ."),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    },
    "ctrl-l-clears-screen": {
        # #185: Ctrl-L clears the screen and redraws the typed input at the top.
        "script": [reply("cleared input sent")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "alpha omega"),
            ("idle", 0.3),
            ("key", "ctrl-l"),
            ("idle", 0.5),
            ("show", "after Ctrl-L at the prompt"),
            ("expect", "input_at_top", "❯ alpha omega"),
            ("expect", "screen_lacks", "session ID"),
            ("key", "enter"),
            ("wait", "cleared input sent", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "status_row_last"),
        ],
    },
    "cancelled-typeahead-discarded": {
        # #185: input queued during a cancelled command is never submitted.
        "script": [reply("fresh reply")],
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("type", "!sleep 5"),
            ("key", "enter"),
            ("idle", 0.8),
            ("type", "stale typed input"),
            ("key", "enter"),
            ("wait", "queued", 5),
            ("key", "ctrl-c"),
            ("wait", "interrupt", 5),
            ("wait_status", "scripted / low", 5),
            ("idle", 1.0),
            ("show", "after Ctrl-C with queued input"),
            ("expect", "screen_lacks", "❯ stale typed input"),
            ("expect", "screen_lacks", "fresh reply"),
            ("expect", "screen_has", "(blocked) ❯"),
            ("type", "must not continue"), ("key", "enter"),
            ("wait", "error: the last run ended with effect_unknown", 5),
            ("expect", "screen_lacks", "fresh reply"),
            ("type", "/reset"), ("key", "enter"),
            ("wait", "fresh session; the conversation so far is no longer sent", 5),
            ("type", "fresh question"),
            ("key", "enter"),
            ("wait", "fresh reply", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "status_row_last"),
        ],
    },
    "resize-while-typing": {
        "script": [reply("unused")],
        "steps": [
            ("idle", 1.0),
            ("type", "typing before a resize"),
            ("resize", 24, 50),
            ("idle", 0.8),
            ("show", "after resizing to 50 columns"),
            ("expect", "rule_width", 50),
            ("expect", "screen_has", "❯ typing before a resize"),
        ],
    },
    "narrow-terminal": {
        "size": (10, 18),
        "script": [reply("ok")],
        "steps": [
            ("idle", 1.0),
            ("type", "hello narrow world"),
            ("idle", 0.4),
            ("show", "an 18-column terminal"),
            ("expect", "no_rules"),
        ],
    },
}

SCENARIOS["file-diffs-no-color"] = {**SCENARIOS["file-diffs"], "no_color": True}
SCENARIOS["file-diffs-line-endings-and-deletions-no-color"] = {**SCENARIOS["file-diffs-line-endings-and-deletions"], "no_color": True}
SCENARIOS["agents-live-wait-no-color"] = {**SCENARIOS["agents-live-wait"], "no_color": True}
SCENARIOS["agents-during-parent-exec-no-color"] = {**SCENARIOS["agents-during-parent-exec"], "no_color": True}
SCENARIOS["markdown-replies-no-color"] = {**SCENARIOS["markdown-replies"], "no_color": True}
SCENARIOS["colour-palette-no-color"] = {**SCENARIOS["colour-palette"], "no_color": True}
SCENARIOS["lively-indicator-no-color"] = {**SCENARIOS["lively-indicator"], "no_color": True}
SCENARIOS["fresh-prompt-symlinked-root"] = {**SCENARIOS["fresh-prompt"], "symlink_workspace": True}
for name, options in [("fresh-prompt-no-color", {"no_color": True}),
                      ("fresh-prompt-narrow", {"size": (24, 71)})]:
    SCENARIOS[name] = {
        "script": [reply("Welcome follow-up works.")],
        **options,
        "steps": [
            ("wait_status", "scripted / low", 5),
            ("show", name),
            ("expect", "compact_welcome"),
            ("expect", "screen_lacks", "▝▙▄▄▄▄▄▄▄▄▄▟▘"),
            ("type", "hello"), ("key", "enter"),
            ("wait", "Welcome follow-up works.", 5),
            ("wait_status", "scripted / low", 5),
            ("expect", "region_after_output"), ("expect", "status_row_last"),
        ],
    }

# The short, styled second column needs just one cell plus the three-cell separator.
for name, size, first_width, body, chunks in [
    ("markdown-table-wrap", (24, 23), 19, "x" * 20, ["x" * 19, "x"]),
    ("markdown-table-fits", (24, 80), 20, "x" * 20, ["x" * 20]),
    ("markdown-table-wrap-narrow-tall", (24, 16), 12, "red green blue gold", ["red green", "blue gold"]),
    # This table fits the physical TTY, but not the reply renderer's 100-cell cap.
    ("markdown-table-wrap-at-cap", (24, 132), 96, "y" * 96 + "tail", ["y" * 96, "tail"]),
]:
    markdown_rows = ["| A | B |", "| --- | --- |", f"| {body} | **Z** |"]
    table_rows = [f"{'A':<{first_width}} │ B", RULE * (first_width + 1) + "┼" + RULE * 2]
    table_rows += [f"{chunk:<{first_width}} │" + (" Z" if i == 0 else "")
                   for i, chunk in enumerate(chunks)]
    if name == "markdown-table-wrap-narrow-tall":
        for number in range(40):
            markdown_rows.append(f"| row {number:02} | Z |")
            table_rows.append(f"{'row %02d' % number:<{first_width}} │ Z")
    SCENARIOS[name] = {
        "size": size,
        "script": [reply("\n".join(["Table start.", "", *markdown_rows, "", "Table end."]))],
        "steps": [
            ("wait", "Ctrl-D exit", 5),
            ("type", "Show a table"), ("key", "enter"),
            ("wait_regex", r"^✓ ", 5),
            ("show", "Styled Markdown table after the scripted reply"),
            ("expect", "markdown_table_rows", table_rows),
            ("expect", "raw_has", "\x1b[1mZ\x1b[0m"),
            ("key", "ctrl-d"), ("exit", 0, "", 5),
        ],
    }

KEYS = {"enter": "\r", "ctrl-c": "\x03", "ctrl-u": "\x15", "ctrl-l": "\x0c", "esc": "\x1b",
        "left": "\x1b[D", "up": "\x1b[A", "down": "\x1b[B", "tab": "\t", "backspace": "\x7f",
        "ctrl-left": "\x1b[1;5D", "ctrl-right": "\x1b[1;5C", "alt-backspace": "\x1b\x7f",
        "alt-d": "\x1bd", "ctrl-d": "\x04", "ctrl-e": "\x05", "ctrl-j": "\n", "alt-enter": "\x1b\r"}


class Session:
    """One reagent process in a pty, with the emulator reading its output."""

    def __init__(self, binary, workspace, script_path, size, extra_env=None, retry=False, agents=False, context_gc=False, chatgpt=False, login=False, default_model=False, run_prompt=None, anthropic=False, fast=False, home=None, startup_argv=None, recap=True, web_search=False, gemini=False):
        self.workspace, self.home = workspace, home or workspace
        self.rows, self.cols = size
        self.raw = bytearray()
        self.no_color = "NO_COLOR" in (extra_env or {})
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.term = Terminal(self.rows, self.cols)
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", self.rows, self.cols, 0, 0))
            env = dict(os.environ, TERM="xterm-256color")
            env.pop("NO_COLOR", None)
            # Ambient gateway credentials would conflict with the fixture keys scenarios set.
            for name in ("ANTHROPIC_AUTH_TOKEN", "REAGENT_OPENAI_API_KEY_COMMAND", "REAGENT_ANTHROPIC_API_KEY_COMMAND",
                         "REAGENT_ANTHROPIC_AUTH_TOKEN_COMMAND", "REAGENT_GEMINI_API_KEY_COMMAND"):
                env.pop(name, None)
            env.update(extra_env or {})
            env.update(HOME=self.home, XDG_CACHE_HOME=os.path.join(self.home, ".cache"),
                       XDG_CONFIG_HOME=os.path.join(self.home, ".config"))
            args = [binary, "run" if run_prompt is not None else "chat", "--workspace", workspace]
            if startup_argv is not None:
                os.chdir(workspace)
                args = [binary] + startup_argv
            elif login:
                args = [binary, "login"]
            elif chatgpt:
                args += ["--openai-auth", "chatgpt", "--no-project-instructions"]
                if default_model:
                    env["REAGENT_MODEL"] = ""
                else:
                    args += ["--model", "gpt-6-luna"]
            elif gemini:
                args += ["--model", "gemini-4-hydrogen", "--no-project-instructions"]
            elif anthropic:
                args += ["--model", "claude-haiku-5-5", "--no-project-instructions"]
            elif context_gc:
                args += ["--context-gc", "--no-project-instructions", "--model", "gpt-6.1-sol"]
            elif agents:
                args += ["--no-project-instructions", "--model", "gpt-6.1-sol"]
                if recap:
                    args.append("--recap")
            elif retry:
                args += ["--model-retry-window", "5s", "--no-project-instructions", "--model", "gpt-6-luna"]
            elif fast:
                args += ["--model", "gpt-6.1-sol", "--reasoning-effort", "medium", "--no-project-instructions"]
            elif web_search:
                args += ["--web-search", "--model", "gpt-6.1-sol", "--reasoning-effort", "low", "--no-project-instructions"]
            elif script_path is None:
                args += ["--model", "gpt-6.1-sol", "--reasoning-effort", "medium", "--no-project-instructions"]
            else:
                args += ["--scripted", script_path, "--reasoning-effort", "low"]
            if run_prompt is not None:
                args.append(run_prompt)
            os.execve(binary, args, env)
        self.alive = True

    def pump(self, seconds):
        end = time.time() + seconds
        while time.time() < end and self.alive:
            ready, _, _ = select.select([self.fd], [], [], 0.02)
            if not ready:
                continue
            try:
                data = os.read(self.fd, 65536)
            except OSError:
                data = b""
            if not data:
                self.alive = False
                break
            self.raw += data
            self.term.feed(self.decoder.decode(data))
            for answer in self.term.replies:
                os.write(self.fd, answer.encode())
            self.term.replies.clear()

    def send(self, text):
        for ch in text:
            os.write(self.fd, ch.encode())
            self.pump(0.01)

    def wait_for(self, text, seconds, status=False):
        def drawn():
            if not status:
                return any(text in line for line in self.term.text())
            screen = self.term.screen()
            rules = region_rows(screen)
            return bool(rules and rules[-1] + 1 < len(screen) and
                        text in screen[rules[-1] + 1])

        end = time.time() + seconds
        while time.time() < end and self.alive:
            if drawn():
                return True
            self.pump(0.05)
        return drawn()

    def resize(self, rows, cols):
        self.resize_mark = len(self.raw)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        os.kill(self.pid, signal.SIGWINCH)
        self.term = self.term.resized(rows, cols)
        self.rows, self.cols = rows, cols

    def close(self):
        # Keep reading while the process exits: closing a terminal can wait for
        # pending output to drain, and a real terminal would read it.
        try:
            if self.alive:
                os.kill(self.pid, signal.SIGKILL)
        except OSError:
            pass
        end = time.time() + 5
        while time.time() < end:
            try:
                pid, _ = os.waitpid(self.pid, os.WNOHANG)
            except ChildProcessError:
                break
            if pid:
                break
            ready, _, _ = select.select([self.fd], [], [], 0.05)
            if ready:
                try:
                    os.read(self.fd, 65536)
                except OSError:
                    pass
        os.close(self.fd)


# Checks return an error message, or None when they pass.

def region_rows(screen):
    rules = [i for i, line in enumerate(screen) if line and set(line) == {RULE}]
    return rules[-2:] if len(rules) >= 2 else None


def check_region_after_output(s):
    rules = region_rows(s.term.screen())
    if not rules:
        return "no prompt region on screen"
    top = rules[0]
    blank = 0
    for line in reversed(s.term.screen()[:top]):
        if line:
            break
        blank += 1
    if blank > 1:
        return "%d blank rows between earlier output and the prompt region" % blank
    return None


def check_status_row_last(s):
    screen = s.term.screen()
    rules = region_rows(screen)
    if not rules:
        return "no prompt region on screen"
    below = [line for line in screen[rules[1] + 1:] if line]
    if not below:
        return "nothing under the bottom rule"
    return None


def check_input_at_top(s, text):
    rules = region_rows(s.term.screen())
    if not rules or rules[0] != 0:
        return "prompt region is not at the top of the screen: rules at %r" % (rules,)
    return None if any(text in line for line in s.term.screen()[:rules[1]]) else "input row lacks %r" % text


def check_screen_has(s, text):
    return None if any(text in line for line in s.term.screen()) else "screen lacks %r" % text


def check_mcp_review(s):
    rows = {row.strip() for row in s.term.screen()}
    if not any(row.startswith("MCP consent ") for row in rows):
        return "Missing MCP consent header"
    for line in ['Server alias: "local"', f'Endpoint: "{s.mcp_endpoint}"',
                 f'Tool: "{MCP_TOOL}"', "Authentication: anonymous",
                 r'Arguments: {"note":"before\u001b[9666m\nafter\u202e"}',
                 "Warning: this tool may write to an external system.", "1  Allow once", "❯ 2  Deny"]:
        if line not in rows:
            return f"MCP review did not show {line!r} on a screen row"


def check_screen_lacks(s, text):
    return "screen still shows %r" % text if any(text in line for line in s.term.screen()) else None


def check_input_rows(s, expected):
    screen = s.term.screen()
    rules = region_rows(screen)
    actual = screen[rules[0] + 1:rules[1]] if rules else None
    return None if actual == [line.rstrip() for line in expected] else "input rows %r, expected %r" % (actual, expected)


def check_no_suggestions(s):
    screen = s.term.screen()
    rules = region_rows(screen)
    if not rules:
        return "no prompt region on screen"
    rows = [row for row in screen[rules[0] + 1:rules[1]] if re.search(r"/[a-z]+(?:\s+\[[^]]+\])*\s{2,}\S", row)]
    return "unexpected command suggestions: %r" % rows if rows else None


def cache_root(home):
    return os.path.join(home, "Library", "Caches") if sys.platform == "darwin" else os.path.join(home, ".cache")


def check_dispatched_prompts(s, expected):
    events = trace_events(os.path.join(cache_root(s.home), "reagent", "runs"))
    actual = [event["data"]["prompt"] for event in events if event.get("type") == "run.started"]
    return None if sorted(actual) == sorted(expected) else "dispatched prompts %r, expected %r" % (actual, expected)


def check_dispatched_prompt_has(s, text):
    events = trace_events(os.path.join(cache_root(s.home), "reagent", "runs"))
    actual = [event["data"]["prompt"] for event in events if event.get("type") == "run.started"]
    return None if any(text in prompt for prompt in actual) else "no dispatched prompt has %r: %r" % (text, actual)


def check_input_history(s, expected):
    key = hashlib.sha256(os.fsencode(os.path.realpath(s.workspace))).hexdigest()
    path = os.path.join(cache_root(s.home), "reagent", "input-history", key + ".json")
    if not os.path.isfile(path):
        return "workspace input history file is missing"
    if os.stat(path).st_mode & 0o777 != 0o600:
        return "workspace input history is not private (0600)"
    with open(path) as history:
        actual = json.load(history)
    return None if actual == expected else "input history %r, expected %r" % (actual, expected)


def check_line_count(s, text, count):
    actual = sum(line.strip() == text for line in s.term.text())
    return None if actual == count else "%r appeared %d times, expected %d" % (text, actual, count)


def check_raw_has(s, text):
    return None if text.encode() in s.raw else "terminal output never contained %r" % text


def check_raw_lacks(s, text):
    return "terminal output contained %r" % text if text.encode() in s.raw else None


def check_all_lines(s, lines):
    seen = s.term.text()
    missing = [line for line in lines if not any(line in row for row in seen)]
    if missing:
        return "%d of %d lines never reached the terminal, first: %r" % (len(missing), len(lines), missing[0])
    return None


def check_all_lack(s, lines):
    seen = s.term.text()
    found = [line for line in lines if any(line in row for row in seen)]
    return "unexpected startup text: %s" % found if found else None


def check_rule_width(s, width):
    widths = {len(line) for line in s.term.screen() if line and set(line) == {RULE}}
    return None if widths == {width} else "rule widths on screen: %s, want %d" % (sorted(widths), width)


def check_all_count(s, text, count):
    actual = sum(line.count(text) for line in s.term.text())
    return None if actual == count else "%r occurred %d times, expected %d" % (text, actual, count)


def check_compact_welcome(s):
    screen = s.term.screen()
    rules = region_rows(screen)
    if not rules:
        return "missing live prompt frame"
    header = [line for line in screen[:rules[0]] if line]
    if len(header) > 5:
        return "welcome is longer than five rows: %r" % header
    return None if any("~" in line for line in header) else "welcome lacks shortened workspace"


def check_quiet_summary(s):
    summaries = [line for line in s.term.text() if "1 tool call" in line and "30 tokens" in line]
    if len(summaries) != 1:
        return "expected one tool/token summary, got %r" % summaries
    noise = [line for line in s.term.text() if "tree cost:" in line or "listings" in line or " cached)" in line]
    return "detailed completion noise: %r" % noise if noise else None


def check_submitted_unframed(s, message):
    lines = s.term.text()
    for index in range(len(lines) - len(message) + 1):
        if lines[index:index + len(message)] != message:
            continue
        neighbors = lines[max(0, index - 1):index] + lines[index + len(message):index + len(message) + 1]
        if any(line and set(line) == {RULE} for line in neighbors):
            return "submitted message still has a frame"
        return None
    return "submitted message is missing: %r" % message


def check_no_adjacent_rules(s):
    lines = s.term.text()
    return "adjacent transcript rules" if any(
        left and right and set(left) == set(right) == {RULE}
        for left, right in zip(lines, lines[1:])
    ) else None


def check_no_rules(s):
    return "rules drawn on a narrow terminal" if any(line and set(line) == {RULE} for line in s.term.screen()) else None


def indicator_line(s):
    lines = [line for line in s.term.screen() if "⚗" in line]
    return lines[0] if len(lines) == 1 else ""


def check_indicator(s, phrase):
    screen = s.term.screen()
    rules = region_rows(screen)
    line = indicator_line(s)
    words = WRITING_PHRASE_PATTERN if phrase == "writing" else re.escape(phrase)
    pattern = r"^[·∘°]⚗ " + words + r" · \d+\.\ds · ~\d+ output tokens$"
    if not re.fullmatch(pattern, line):
        return "indicator lacks animated glyph, phrase, elapsed time or output estimate: %r" % line
    if not rules or rules[0] == 0 or screen[rules[0] - 1] != line:
        return "indicator is not immediately above the input frame"
    if "gpt-6.1-sol" not in screen[rules[1] + 1] or "step 1" not in screen[rules[1] + 1]:
        return "model and step are not retained in the status row below the input frame"
    return None


def check_resize_painted(s):
    screen = s.term.screen()
    rules = region_rows(screen) or []
    painted = s.raw[getattr(s, "resize_mark", len(s.raw)):].decode("utf-8", "replace")
    new_rule = re.search("─{%d}(?:\\x1b\\[0m)?\\r?\\n" % s.cols, painted)
    if new_rule and len(rules) >= 2 and s.term.row == rules[-2] + 1 and len(screen[rules[-1]]) == s.cols:
        return None
    return "resized input frame has not been repainted yet"


def check_file_diff_style(s):
    raw = s.raw.decode("utf-8", "replace")
    if s.no_color:
        return "NO_COLOR emitted diff styling" if re.search(r"\x1b\[[0-9;]*m", raw) else None
    for sequence in ["\x1b[38;5;252;48;5;22m", "\x1b[38;5;252;48;5;52m"]:
        if sequence not in raw:
            return "missing diff background role: %r" % sequence
    return None


def check_indicator_style(s):
    raw = s.raw.decode("utf-8", "replace")
    styled_indicator = re.search(r"\x1b\[1m\x1b\[38;5;86m[·∘°]⚗ ", raw)
    if s.no_color:
        if re.search(r"\x1b\[[0-9;]*m[·∘°]⚗ ", raw):
            return "NO_COLOR indicator still has ANSI styling"
        return None
    return None if styled_indicator else "indicator was not drawn in bold accent teal"


def check_exec_tail(s, expected, command):
    screen = s.term.screen()
    rules = region_rows(screen)
    if not rules or rules[0] < len(expected) + 1:
        return "running output is not above an input frame"
    header = screen[rules[0] - len(expected) - 1]
    if not re.match(r"^[·∘°]⚗ running .*" + re.escape(command), header):
        return "tail is not immediately below its running argv: %r" % header
    actual = screen[rules[0] - len(expected):rules[0]]
    for line, prefix in zip(actual, expected):
        if not line.startswith("    " + prefix):
            return "tail lines differ: %r, expected prefixes %r" % (actual, expected)
    if len(expected) > 5:
        return "exec tail exceeded five lines"
    return None


def check_fresh_exec_clock(s):
    line = indicator_line(s)
    return None if re.search(r" · 0\.\ds$", line) else "next command did not reset its clock: %r" % line


def check_exec_result_row(s):
    rows = [line for line in s.term.text() if re.match(r"^  ✓ exec .* → exit 0 in ", line)]
    return None if len(rows) == 1 else "expected one ordinary exec result row, got %r" % rows


def check_markdown_links(s):
    raw = s.raw.decode("utf-8", "replace")
    text = "\n".join(s.term.text())
    if s.no_color:
        if re.search(r"\x1b\[[0-9;]*m|\x1b\]8;", raw):
            return "NO_COLOR emitted Markdown styling or hyperlinks"
        for literal in ["```rust", "```diff", "[Docs](https://example.invalid/docs)"]:
            if literal not in text:
                return "plain Markdown changed: " + literal
        return None
    if "```" in text or "https://example.invalid" in text:
        return "styled reply still shows fences or hyperlink destination"
    for row in ["│ rust", "│ let ready = true;", "Docs", "│ diff", "│ -old", "│ +new"]:
        if row not in text:
            return "missing rendered Markdown: " + row
    for sequence in ["\x1b]8;;https://example.invalid/docs\x1b\\\x1b[4mDocs\x1b[24m\x1b]8;;\x1b\\",
                     "\x1b[38;5;174m-old\x1b[0m", "\x1b[38;5;114m+new\x1b[0m"]:
        if sequence not in raw:
            return "missing hyperlink or diff style: %r" % sequence
    if s.term.unhandled:
        return "unhandled terminal sequences: %r" % s.term.unhandled
    return None


def check_markdown_table_rows(s, expected):
    # Compare every physical row, including any unintended PTY wrap or duplicate.
    text = s.term.text()
    if text.count("Table start.") != 1 or text.count("Table end.") != 1:
        return "expected exactly one pair of Markdown table markers"
    actual = text[text.index("Table start.") + 1:text.index("Table end.")]
    expected = ["", *expected, ""]
    return None if actual == expected else "Markdown table rows %r, expected %r" % (actual, expected)


def check_palette(s):
    raw = s.raw.decode("utf-8", "replace")
    if s.no_color:
        if re.search(r"\x1b\[[0-9;]*m", raw):
            return "NO_COLOR emitted text styling"
        return None if "## Palette sample" in raw else "plain Markdown heading changed"
    for styled in ["\x1b[38;5;252;48;5;236m❯ Show the palette.\x1b[0m",
                   "\x1b[1m\x1b[38;5;86mPalette sample\x1b[0m",
                   "\x1b[38;5;245mread_file\x1b[0m",
                   "\x1b[38;5;86mwrite_file\x1b[0m",
                   "\x1b[38;5;99mexec\x1b[0m",
                   "\x1b[38;5;174m✗\x1b[0m",
                   "\x1b[38;5;114m✓\x1b[0m"]:
        if styled not in raw:
            return "missing palette role: %r" % styled
    return None


def check_fixture_started(s, name):
    return None if os.path.exists(os.path.join(s.workspace, name)) else "fixture has not started: " + name


def check_agent_notice_once(s):
    raw = s.raw.decode("utf-8", "replace")
    if s.no_color and re.search(r"\x1b\[[0-9;]*m", raw):
        return "NO_COLOR emitted text styling"
    count = raw.count("↳ t1 long-worker-")
    return None if count == 1 else "agent notice appeared %d times in terminal output" % count


def check_agent_notice_width(s):
    notices = re.findall(r"  ↳ t1 long-worker-[^\r\n]*", s.raw.decode("utf-8", "replace"))
    if len(notices) != 1 or len(notices[0]) >= s.cols or not notices[0].endswith("…"):
        return "run-mode agent notice is not one bounded line: %r" % notices
    return None


CHECKS = {
    "mcp_review": check_mcp_review,
    "fixture_started": check_fixture_started,
    "agent_notice_width": check_agent_notice_width,
    "agent_notice_once": check_agent_notice_once,
    "palette": check_palette,
    "markdown_links": check_markdown_links,
    "markdown_table_rows": check_markdown_table_rows,
    "region_after_output": check_region_after_output,
    "input_at_top": check_input_at_top,
    "status_row_last": check_status_row_last,
    "screen_has": check_screen_has,
    "screen_lacks": check_screen_lacks,
    "line_count": check_line_count,
    "input_rows": check_input_rows,
    "no_suggestions": check_no_suggestions,
    "dispatched_prompts": check_dispatched_prompts,
    "dispatched_prompt_has": check_dispatched_prompt_has,
    "input_history": check_input_history,
    "raw_has": check_raw_has,
    "raw_lacks": check_raw_lacks,
    "all_lines": check_all_lines,
    "all_lack": check_all_lack,
    "rule_width": check_rule_width,
    "no_rules": check_no_rules,
    "all_count": check_all_count,
    "compact_welcome": check_compact_welcome,
    "quiet_summary": check_quiet_summary,
    "submitted_unframed": check_submitted_unframed,
    "no_adjacent_rules": check_no_adjacent_rules,
    "indicator": check_indicator,
    "resize_painted": check_resize_painted,
    "file_diff_style": check_file_diff_style,
    "indicator_style": check_indicator_style,
    "exec_tail": check_exec_tail,
    "fresh_exec_clock": check_fresh_exec_clock,
    "exec_result_row": check_exec_result_row,
}


def show(s, label):
    print("  ── %s (%dx%d, cursor %d:%d, %d scrollback rows)" % (
        label, s.rows, s.cols, s.term.row + 1, s.term.col + 1, len(s.term.scrollback)))
    for i, line in enumerate(s.term.screen()):
        print("  %2d│%s" % (i + 1, line))


def session_checkpoints(home):
    directory = os.path.join(cache_root(home), "reagent", "sessions")
    checkpoints = {}
    if os.path.isdir(directory):
        for session_id in os.listdir(directory):
            path = os.path.join(directory, session_id, "checkpoint.json")
            if os.path.isfile(path):
                with open(path, "rb") as checkpoint:
                    checkpoints[session_id] = checkpoint.read()
            else:
                checkpoints[session_id] = None
    return checkpoints


def trace_events(workspace):
    events = []
    for directory, _, files in os.walk(workspace):
        if "events.jsonl" in files:
            with open(os.path.join(directory, "events.jsonl")) as trace:
                events += [json.loads(line) for line in trace]
    return events


def start_mcp_consent_fixture(workspace, failures, registered_read):
    tool_name = "read_note" if registered_read else MCP_TOOL
    # One listener serves both endpoints so a wrongly routed request also fails the scenario.
    provider_step = 0
    revisions, calls = [], []

    def provider_output(request, step):
        if not {"mcp_describe", "mcp_call"} <= {tool.get("name") for tool in request["tools"]}:
            failures.append(f"MCP fixture Model Step {step} did not declare discovery and invocation")

        def call(name, arguments):
            return [{"type": "function_call", "id": f"fc_{step}", "call_id": f"tty-{step}",
                     "name": name, "arguments": json.dumps(arguments), "status": "completed"}]

        def outcome(ordinal):
            for item in reversed(request["input"]):
                if item.get("type") == "function_call_output" and item.get("call_id") == f"tty-{ordinal}":
                    return json.loads(item["output"])
            failures.append(f"Model Step {step} did not receive the result of MCP call tty-{ordinal}")
            return {}

        # Describe, propose and finish on each side of /reset; then repeat the approved payload.
        target = {"server": "local", "tool": tool_name}
        if step in (1, 4):
            return call("mcp_describe", target)
        if step in (2, 5, 7):
            if step != 7:
                described = outcome(step - 1)
                revision = (described.get("data") or {}).get("revision")
                if described.get("ok") is not True or not isinstance(revision, str) or not revision or revision in revisions:
                    failures.append(f"MCP description did not return a fresh revision at Model Step {step}")
                revisions.append(revision or "")
            return call("mcp_call", dict(target, revision=revisions[-1], arguments_json=json.dumps(MCP_ARGUMENTS)))
        result = outcome(step - 1)
        if step == 6 or (step == 3 and registered_read):
            if result.get("ok") is not True or MCP_RESULT not in json.dumps(result.get("data")):
                failures.append(f"Approved MCP call did not return the fixture result: {result!r}")
            text = MCP_ALLOWED
        elif step in (3, 8):
            if (result.get("ok"), result.get("code"), result.get("effect")) != (False, "permission_denied", "none"):
                failures.append(f"MCP denial did not return a no-effect failure: {result!r}")
            text = MCP_DENIED if step == 3 else MCP_REPEAT_DENIED
        else:
            failures.append(f"Unexpected Model Step {step} in MCP fixture")
            text = "Unexpected MCP fixture request."
        return [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}]

    class Handler(http.server.BaseHTTPRequestHandler):
        def setup(self):
            self.request.setblocking(True)  # Accepted sockets can inherit O_NONBLOCK on macOS.
            super().setup()

        def send_body(self, status, content_type, body=b""):
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            nonlocal provider_step
            try:
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                if self.path == "/v1/responses":
                    provider_step += 1
                    output = provider_output(request, provider_step)
                    response = {"id": f"mcp-fixture-{provider_step}", "model": "gpt-6.1-sol", "status": "completed",
                                "output": output, "usage": {"input_tokens": 11, "output_tokens": 3}}
                    event = json.dumps({"type": "response.completed", "response": response})
                    self.send_body(200, "text/event-stream", f"event: response.completed\ndata: {event}\n\n".encode())
                    return
                if self.path != "/mcp":
                    raise ValueError(f"unexpected path {self.path!r}")
                if "Authorization" in self.headers:
                    failures.append("Anonymous MCP fixture received an Authorization header")
                method = request["method"]
                if method == "initialize":
                    result = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}},
                              "serverInfo": {"name": "tty-fixture", "version": "1"}}
                elif method == "notifications/initialized":
                    self.send_body(202, "application/json")
                    return
                elif method == "tools/list":
                    result = {"tools": [{"name": tool_name, "inputSchema": {
                        "type": "object", "properties": {"note": {"type": "string"}}, "required": ["note"]}}]}
                elif method == "tools/call":
                    calls.append(request)
                    if request.get("params") != {"name": tool_name, "arguments": MCP_ARGUMENTS}:
                        failures.append("MCP call did not forward the exact reviewed tool and arguments")
                    result = {"content": [{"type": "text", "text": MCP_RESULT}]}
                else:
                    raise ValueError(f"unexpected MCP method {method!r}")
                body = json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}).encode()
                self.send_body(200, "application/json", body)
            except (KeyError, TypeError, ValueError) as error:
                failures.append(f"Invalid MCP fixture request: {error}")
                self.send_error(400)

        def log_message(self, *args):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    origin = f"http://127.0.0.1:{server.server_port}"
    endpoint = origin + "/mcp"
    config = "Library/Application Support" if sys.platform == "darwin" else ".config"
    directory = os.path.join(workspace, config, "reagent")
    os.makedirs(directory, mode=0o700)
    fd = os.open(os.path.join(directory, "mcp.json"), os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as fixture:
        entry = {"url": endpoint}
        if registered_read:
            entry["read_only_tools"] = [tool_name]
        json.dump({"servers": {"local": entry}}, fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, origin, endpoint, calls


def run(binary, name, scenario, workspace):
    failures = []
    script_path = None
    consent_root = tempfile.TemporaryDirectory(prefix="reagent-tty-consent-") if scenario.get("workspace_consent") else None
    if scenario.get("file_diffs"):
        for path, content in [("alpha.txt", "header\nold\nmiddle\ntail\n"), ("beta.txt", "first\nsecond\n")]:
            with open(os.path.join(workspace, path), "w", encoding="utf-8") as fixture:
                fixture.write(content)
    if scenario.get("skills"):
        os.makedirs(os.path.join(workspace, ".agents", "skills", "deploy"))
        with open(os.path.join(workspace, ".agents", "skills", "deploy", "SKILL.md"), "w", encoding="utf-8") as fixture:
            manual = "disable-model-invocation: true\n" if scenario.get("manual_skill") else ""
            fixture.write("---\ndescription: Deploy the app\n" + manual + "---\nDeploy $ARGUMENTS carefully.\n")
    if scenario.get("slow_read"):
        with open(os.path.join(workspace, "dense.txt"), "w") as dense:
            dense.write("x\n" * 500000)
    if "script" in scenario:
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            f.write(json.dumps(scenario["script"]).replace("__CONSENT__", consent_root.name) if consent_root else json.dumps(scenario["script"]))
            script_path = f.name
    extra_env = {"REAGENT_OPENAI_AUTH": "auto"}
    if scenario.get("image_tools"):
        def chunk(kind, data):
            return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
        if scenario.get("image_orientation"):
            exif = b"II" + struct.pack("<HIH", 42, 8, 1) + struct.pack("<HHIHHI", 0x112, 3, 1, 6, 0, 0)
            pixels = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 3, 2, 8, 6, 0, 0, 0))
                      + chunk(b"eXIf", exif) + chunk(b"IDAT", zlib.compress((b"\x00" + b"\x00\x00\xff\xff" * 3) * 2)) + chunk(b"IEND", b""))
        else:
            pixels = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0))
                      + chunk(b"IDAT", zlib.compress(b"\x00\x00\x00\xff\xff")) + chunk(b"IEND", b""))
        with open(os.path.join(workspace, "input.png"), "wb") as fixture:
            fixture.write(pixels)
    if scenario.get("no_color"):
        extra_env["NO_COLOR"] = "1"
    if scenario.get("exec_tail") or scenario.get("stalled_exec") or scenario.get("queue_gate"):
        with open(os.path.join(workspace, "tty-tail.py"), "w", encoding="utf-8") as fixture:
            fixture.write(EXEC_TAIL_SCRIPT)
    server = None
    gates = {name: threading.Event() for name in ("advance", "finish")}
    stream_requests, stream_bodies = [], {}
    stream_done = threading.Event()
    preview_parts = ["First live line.\n"]
    stream_tail = "Second live line.\nFinal tail."
    if scenario.get("markdown_stream"):
        preview_parts = ["First live line.\n```rust\n", "let ready = true;\n",
                         "```\n[Docs](https://example.invalid/docs)\n```diff\n", "-old\n", "+new\n"]
        stream_tail = "```\nFinal tail."
    if scenario.get("large_stream"):
        preview_parts = ["PREVIEW FIRST LINE\n```rust\n"]
        for start in range(0, 2048, 128):
            preview_parts.append("".join(f'let row_{row:04} = "' + "x" * 48 + '";\n' for row in range(start, start + 128)))
        preview_parts += ["**PREVIEW TAIL READY**\n", "UNFINISHED GIANT LINE " + "u" * 40000]
        stream_tail = "\n```\nFinal tail."
    stream_reply = "".join(preview_parts) + stream_tail
    startup_requests, startup_before = [], {}
    startup_seeds = scenario.get("startup_seeds", [])
    if "startup_argv" in scenario:
        if scenario.get("startup_alias"):
            os.symlink(workspace, os.path.join(workspace, "workspace-alias"))

        class StartupHandler(http.server.BaseHTTPRequestHandler):
            def setup(self):
                # macOS accepted sockets need not inherit the listener's blocking mode.
                self.request.setblocking(True)
                super().setup()

            def do_POST(self):
                startup_requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
                ordinal = len(startup_requests)
                text = f"Seed answer {ordinal}." if ordinal <= len(startup_seeds) else "Startup follow-up accepted."
                response = {"id": f"startup-{ordinal}", "status": "completed", "model": "gpt-6.2-sol",
                            "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}],
                            "usage": {"input_tokens": 11, "output_tokens": 3}}
                body = json.dumps(response).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), StartupHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        extra_env.update(API_PROXY_PROVIDER="openai", API_PROXY_URL=f"http://127.0.0.1:{server.server_port}/v1/responses",
                         OPENAI_API_KEY="", ANTHROPIC_API_KEY="", ANTHROPIC_AUTH_TOKEN="", REAGENT_OPENAI_API_KEY_COMMAND="",
                         REAGENT_ANTHROPIC_API_KEY_COMMAND="", REAGENT_ANTHROPIC_AUTH_TOKEN_COMMAND="", REAGENT_MODEL="",
                         REAGENT_OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}",
                         REAGENT_ANTHROPIC_BASE_URL=f"http://127.0.0.1:{server.server_port}",
                         REAGENT_CONTEXT_WINDOW_TOKENS="", REAGENT_CONTEXT_GC_AGE_STEPS="", REAGENT_CONTEXT_GC_CONSOLIDATE="")
        seed_env = dict(os.environ, **extra_env, HOME=workspace,
                        XDG_CACHE_HOME=cache_root(workspace), XDG_CONFIG_HOME=os.path.join(workspace, ".config"))
        for ordinal, (location, prompt) in enumerate(startup_seeds):
            destination = workspace if location == "current" else os.path.join(workspace, "other-workspace")
            os.makedirs(destination, exist_ok=True)
            seeded = subprocess.run([binary, "chat", "--no-project-instructions"], input=prompt + "\n", text=True,
                                    cwd=destination, env=seed_env, capture_output=True, timeout=15)
            after = session_checkpoints(workspace)
            created = after.keys() - startup_before.keys()
            if seeded.returncode or len(created) != 1 or len(startup_requests) != ordinal + 1:
                server.shutdown()
                server.server_close()
                return [f"offline startup seed failed: exit {seeded.returncode}; {seeded.stderr}"]
            # A deterministic checkpoint clock exercises ordering without sleeps or timestamp ties.
            checkpoint = os.path.join(cache_root(workspace), "reagent", "sessions", created.pop(), "checkpoint.json")
            os.utime(checkpoint, (1735689600 + ordinal * 60, 1735689600 + ordinal * 60))
            startup_before = after
    if scenario.get("live_stream"):
        class StreamHandler(http.server.BaseHTTPRequestHandler):
            def setup(self):
                self.request.setblocking(True)
                super().setup()

            def do_POST(self):
                request = self.rfile.read(int(self.headers["Content-Length"]))
                ordinal = len(stream_requests) + 1
                stream_requests.append(request.decode())
                if json.loads(request).get("stream") is not True:
                    failures.append("live provider request did not enable streaming")
                first = ordinal == 1
                anthropic = scenario["live_stream"] == "anthropic"
                gemini = scenario["live_stream"] == "gemini"
                if gemini and (self.path != "/interactions" or self.headers.get("x-goog-api-key") != "offline-fixture" or self.headers.get("Authorization")):
                    failures.append("Gemini request used the wrong endpoint or authentication")
                text = stream_reply if first else "Follow-up after stream."
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                chunks = []

                def send(event):
                    chunk = ("event: " + event.get("event_type", event.get("type", "")) + "\ndata: " + json.dumps(event) + "\n\n").encode()
                    chunks.append(chunk)
                    self.wfile.write(chunk)
                    self.wfile.flush()

                try:
                    if gemini:
                        send({"event_type": "interaction.created", "interaction": {"id": "tty-stream", "status": "in_progress", "model": "gemini-4-hydrogen"}})
                        if first:
                            send({"event_type": "step.start", "index": 0, "step": {"type": "thought"}})
                            send({"event_type": "step.delta", "index": 0, "delta": {"type": "thought_summary", "content": {"type": "text", "text": "PRIVATE REASONING"}}})
                            send({"event_type": "step.delta", "index": 0, "delta": {"type": "thought_signature", "signature": "tty-signature"}})
                            send({"event_type": "step.stop", "index": 0})
                            if not gates["advance"].wait(20):
                                failures.append("stream fixture timed out before text release")
                        index = 1 if first else 0
                        send({"event_type": "step.start", "index": index, "step": {"type": "model_output"}})
                        for part in preview_parts if first else [text]:
                            send({"event_type": "step.delta", "index": index, "delta": {"type": "text", "text": part}})
                        if first:
                            if not gates["finish"].wait(20):
                                failures.append("stream fixture timed out before completion release")
                            send({"event_type": "step.delta", "index": index, "delta": {"type": "text", "text": stream_tail}})
                        send({"event_type": "step.stop", "index": index})
                        send({"event_type": "interaction.completed", "interaction": {"id": "tty-stream", "status": "completed", "model": "gemini-4-hydrogen",
                              "usage": {"total_input_tokens": 10, "total_output_tokens": 12, "total_thought_tokens": 3}}})
                    elif anthropic:
                        send({"type": "message_start", "message": {"id": "tty-stream", "type": "message", "role": "assistant",
                              "model": "claude-haiku-5-5", "content": [], "stop_reason": None,
                              "usage": {"input_tokens": 10, "output_tokens": 1}}})
                        if first:
                            send({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": ""}})
                            send({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "PRIVATE REASONING"}})
                            send({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "tty-signature"}})
                            send({"type": "content_block_stop", "index": 0})
                            if not gates["advance"].wait(20):
                                failures.append("stream fixture timed out before text release")
                        index = 1 if first else 0
                        send({"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}})
                        for part in preview_parts if first else [text]:
                            send({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": part}})
                        if first:
                            if not gates["finish"].wait(20):
                                failures.append("stream fixture timed out before completion release")
                            send({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": stream_tail}})
                        send({"type": "content_block_stop", "index": index})
                        send({"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": None}, "usage": {"output_tokens": 12}})
                        send({"type": "message_stop"})
                    else:
                        if first:
                            send({"type": "response.created", "response": {"usage": {"output_tokens": 1}}})
                            send({"type": "response.reasoning_summary_text.delta", "delta": "PRIVATE REASONING"})
                            if not gates["advance"].wait(20):
                                failures.append("stream fixture timed out before text release")
                            for part in preview_parts:
                                send({"type": "response.output_text.delta", "output_index": 0, "content_index": 0, "delta": part})
                            if not gates["finish"].wait(20):
                                failures.append("stream fixture timed out before completion release")
                            send({"type": "response.output_text.delta", "output_index": 0, "content_index": 0, "delta": stream_tail})
                        result = {"id": "tty-stream", "model": "gpt-6.1-sol", "status": "completed", "output": [
                                  {"type": "message", "status": "completed", "role": "assistant", "content": [{"type": "output_text", "text": text}]}],
                                  "usage": {"input_tokens": 10, "output_tokens": 12}}
                        send({"type": "response.completed", "response": result})
                    stream_bodies[ordinal] = b"".join(chunks).decode()
                except (BrokenPipeError, ConnectionResetError):
                    pass
                finally:
                    if first:
                        stream_done.set()

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), StreamHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        extra_env.update(API_PROXY_PROVIDER="", API_PROXY_URL="", REAGENT_MODEL="",
                         OPENAI_API_KEY="offline-fixture", ANTHROPIC_API_KEY="offline-fixture", GEMINI_API_KEY="offline-fixture",
                         REAGENT_OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}",
                         REAGENT_ANTHROPIC_BASE_URL=f"http://127.0.0.1:{server.server_port}",
                         REAGENT_GEMINI_BASE_URL=f"http://127.0.0.1:{server.server_port}")
    if scenario.get("web_search"):
        class SearchHandler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                if {"type": "web_search"} not in request.get("tools", []):
                    failures.append("chat request did not declare the hosted web search tool")
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()

                def send(event):
                    self.wfile.write(("event: " + event["type"] + "\ndata: " + json.dumps(event) + "\n\n").encode())
                    self.wfile.flush()

                search = {"type": "web_search_call", "id": "ws", "status": "completed",
                          "action": {"type": "search", "query": "rust release"}}
                url = "https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/"
                message = {"type": "message", "status": "completed", "role": "assistant", "content": [
                    {"type": "output_text", "text": "Rust 1.100 is current.", "annotations": [
                        {"type": "url_citation", "start_index": 0, "end_index": 10, "url": url, "title": "Announcing Rust 1.100.0"}]}]}
                try:
                    send({"type": "response.created", "response": {"usage": {"output_tokens": 1}}})
                    send({"type": "response.web_search_call.in_progress", "item_id": "ws", "output_index": 0})
                    send({"type": "response.web_search_call.searching", "item_id": "ws", "output_index": 0})
                    if not gates["advance"].wait(20):
                        failures.append("search fixture timed out before release")
                    send({"type": "response.web_search_call.completed", "item_id": "ws", "output_index": 0})
                    send({"type": "response.output_item.done", "output_index": 0, "item": search})
                    send({"type": "response.output_text.delta", "output_index": 1, "content_index": 0, "delta": "Rust 1.100 is current."})
                    send({"type": "response.output_item.done", "output_index": 1, "item": message})
                    send({"type": "response.completed", "response": {"id": "tty-search", "model": "gpt-6.1-sol", "status": "completed",
                          "output": [search, message], "usage": {"input_tokens": 10, "output_tokens": 6}}})
                except (BrokenPipeError, ConnectionResetError):
                    pass

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), SearchHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        extra_env.update(API_PROXY_URL="", API_PROXY_PROVIDER="", OPENAI_API_KEY="offline-fixture", REAGENT_MODEL="",
                         REAGENT_OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}")
    fast_requests = []
    if scenario.get("fast"):
        class FastHandler(http.server.BaseHTTPRequestHandler):
            def setup(self):
                # Accepted sockets need not inherit the listener's blocking mode on macOS.
                self.request.setblocking(True)
                super().setup()

            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                fast_requests.append(request)
                text = f"Fast fixture reply {len(fast_requests)}."
                response = {"id": "fast-fixture", "status": "completed", "model": "gpt-6.1-sol",
                            "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}],
                            "usage": {"input_tokens": 11, "output_tokens": 3}}
                body = json.dumps(response).encode()
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), FastHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        extra_env.update(API_PROXY_URL="", API_PROXY_PROVIDER="", OPENAI_API_KEY="offline-fixture", REAGENT_MODEL="",
                         ANTHROPIC_API_KEY="offline-fixture",
                         REAGENT_OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}",
                         REAGENT_ANTHROPIC_BASE_URL=f"http://127.0.0.1:{server.server_port}")
    if scenario.get("api_compact"):
        class CompactHandler(http.server.BaseHTTPRequestHandler):
            requests = 0

            def do_POST(self):
                request = self.rfile.read(int(self.headers["Content-Length"]))
                CompactHandler.requests += 1
                first = CompactHandler.requests == 1
                summary = b"Write a handoff summary" in request
                if summary and scenario["api_compact"] == "manual":
                    gates["advance"].wait(15)
                text = "API source reply." if first else "API retained summary." if summary else "API ordinary reply."
                response = {"id": "api-fixture", "object": "response", "status": "completed", "model": "gpt-6.1-sol",
                            "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}],
                            "usage": {"input_tokens": 840000 if first and scenario["api_compact"] == "automatic" else 11, "output_tokens": 3}}
                body = json.dumps(response).encode()
                try:
                    self.send_response(200)
                    self.send_header("Content-Length", str(len(body)))
                    self.send_header("Content-Type", "application/json")
                    self.end_headers()
                    self.wfile.write(body)
                except (BrokenPipeError, ConnectionResetError):
                    pass

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), CompactHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        extra_env.update(API_PROXY_URL="", API_PROXY_PROVIDER="", OPENAI_API_KEY="offline-fixture", REAGENT_MODEL="",
                         REAGENT_OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}")
    if scenario.get("login"):
        class AuthHandler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                issuer = f"http://127.0.0.1:{self.server.server_port}"
                body = json.dumps({"issuer": issuer, "authorization_endpoint": issuer + "/authorize",
                                   "token_endpoint": issuer + "/token"}).encode()
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), AuthHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        # Exercise browser dispatch without launching any browser or contacting OpenAI.
        browser_dir = os.path.join(workspace, "browser-bin")
        os.makedirs(browser_dir)
        for browser_name in ("open", "xdg-open"):
            browser = os.path.join(browser_dir, browser_name)
            with open(browser, "w") as f:
                f.write("#!/bin/sh\nexit 0\n")
            os.chmod(browser, 0o700)
        extra_env.update(REAGENT_OPENAI_AUTH_ISSUER=f"http://127.0.0.1:{server.server_port}",
                         PATH=browser_dir + os.pathsep + os.environ.get("PATH", ""))
    if scenario.get("context_gc"):
        with open(os.path.join(workspace, "gc.txt"), "w") as f:
            f.write("x" * 25000 + "\n")
    if (scenario.get("agents") or scenario.get("context_gc") or scenario.get("chatgpt")) and not scenario.get("live_stream"):
        class AgentHandler(http.server.BaseHTTPRequestHandler):
            root_requests = 0
            child_requests = 0
            lock = threading.Lock()

            def do_POST(self):
                request = self.rfile.read(int(self.headers["Content-Length"]))
                is_child = b"authority granted by your parent" in request
                if is_child:
                    time.sleep(0.05)
                    with self.lock:
                        type(self).child_requests += 1
                        child_number = type(self).child_requests
                    if scenario.get("agents_tool"):
                        if child_number == 1:
                            if not gates["advance"].wait(30):
                                failures.append("child model was not released during the parent exec")
                            output = [{"type": "function_call", "call_id": "child-exec", "name": "exec",
                                       "arguments": json.dumps({"argv": [sys.executable, "tty-tail.py", "agent"], "cwd": "."})}]
                        else:
                            output = [{"type": "message", "status": "completed", "content": [
                                {"type": "output_text", "text": "PRIVATE CHILD REPLY"}]}]
                    elif scenario.get("agents_progress"):
                        decoded = json.loads(request)
                        texts = [part.get("text", "") for item in decoded.get("input", [])
                                 for part in item.get("content", []) if isinstance(part, dict)]
                        nested = any(text.startswith("nested task\n") for text in texts)
                        if nested:
                            gates["finish"].wait(20)
                            output = [{"type": "message", "status": "completed", "content": [
                                {"type": "output_text", "text": "Checks complete.\nPRIVATE CHILD REPLY"}]}]
                        elif child_number == 1:
                            gates["advance"].wait(20)
                            output = [{"type": "function_call", "call_id": "nested-spawn", "name": "spawn",
                                       "arguments": json.dumps({"task": "nested task", "context": {"brief": "independent"}, "name": "nested"})}]
                        elif b"child-probe" not in request:
                            output = [{"type": "function_call", "call_id": "child-probe", "name": "read_file",
                                       "arguments": json.dumps({"path": "absent.txt"})}]
                        elif b"nested-wait" not in request:
                            output = [{"type": "function_call", "call_id": "nested-wait", "name": "wait",
                                       "arguments": json.dumps({"ids": ["nested"]})}]
                        else:
                            output = [{"type": "message", "status": "completed", "content": [
                                {"type": "output_text", "text": "Checks complete.\nPRIVATE CHILD REPLY"}]}]
                    elif scenario.get("agents_write") and child_number == 1:
                        output = [{"type": "function_call", "call_id": "child-create", "name": "write_file",
                                   "arguments": json.dumps({"path": "agent.txt", "content": "written by an agent"})}]
                    else:
                        output = [{"type": "message", "status": "completed", "content": [
                            {"type": "output_text", "text": "Checks complete.\nPRIVATE CHILD REPLY"}]}]
                else:
                    with self.lock:
                        type(self).root_requests += 1
                        number = type(self).root_requests
                    calls = {
                        1: [("spawn", {"task": "check tests", "context": {"brief": "independent"}, "name": "tests", "kind": "teammate"}),
                            ("spawn", {"task": "research", "context": {"brief": "independent"}})],
                        2: [("wait", {"ids": ["t1", "t2"]})],
                        4: [("send", {"name": "tests", "message": "check again"})],
                        5: [("wait", {"ids": ["tests"]})],
                    }.get(number, [])
                    if scenario.get("agents_progress"):
                        calls = [("spawn", {"task": "research task", "context": {"brief": "independent"}, "name": "research"}),
                                 ("wait", {"ids": ["research"]})] if number == 1 else []
                    if scenario.get("agents_tool"):
                        calls = [("spawn", {"task": "hold a child tool", "context": {"brief": "independent"},
                                            "name": LONG_AGENT_NAME, "authority": "write"}),
                                 ("exec", {"argv": [sys.executable, "tty-tail.py", "queue"], "cwd": "."})] if number == 1 else []
                    if scenario.get("agents_retirement"):
                        calls = {
                            1: [("spawn", {"task": "temporary task", "context": {"brief": "independent"}, "name": "temporary"}),
                                ("wait", {"ids": ["temporary"]})],
                            2: [("send", {"name": "temporary", "message": "must not restart a retired task"})],
                        }.get(number, [])
                        if number == 3:
                            results = [json.loads(item["output"]) for item in json.loads(request).get("input", [])
                                       if item.get("type") == "function_call_output" and item.get("call_id") == "c2-0"]
                            if len(results) != 1 or results[0].get("ok") or results[0].get("code") != "send_denied":
                                failures.append("named task retained a Session after delivery: %r" % results)
                    if scenario.get("agents_write"):
                        calls = [("spawn", {"task": "create a file", "context": {"brief": "independent"},
                                            "name": "writer", "authority": "write"}),
                                 ("wait", {"ids": ["writer"]})] if number == 1 else []
                    if scenario.get("workspace_consent") == "noise":
                        calls = {1: [("request_workspace_access", {"path": consent_root.name})],
                                 2: [("switch_workspace", {"path": consent_root.name})]}.get(number, [])
                        for item in json.loads(request).get("input", []):
                            if item.get("type") == "function_call_output" and not json.loads(item["output"]).get("ok"):
                                failures.append("approval/switch tool failed: %s" % item["output"])
                    if scenario.get("chatgpt"):
                        calls = []
                        if self.headers.get("Authorization") != "Bearer tty-access" or not self.headers.get("session_id"):
                            failures.append("ChatGPT request lacked bearer token or session_id")
                        if name == "sol-6-2-model":
                            body = json.loads(request)
                            effort = "high" if number == 1 else "max"
                            if body.get("model") != "gpt-6.2-sol" or body.get("reasoning", {}).get("effort") != effort:
                                failures.append(f"6.2 Sol request did not use gpt-6.2-sol/{effort}")
                            if body.get("text", {}).get("verbosity") != "low" or "service_tier" in body:
                                failures.append("6.2 Sol request lost low verbosity or enabled unverified Fast mode")
                        if name == "astra-model":
                            body = json.loads(request)
                            effort = "low" if number == 1 else "max"
                            if body.get("model") != "gpt-6-astra" or body.get("reasoning", {}).get("effort") != effort:
                                failures.append(f"Astra request did not use gpt-6-astra/{effort}")
                            if body.get("text", {}).get("verbosity") != "low" or "service_tier" in body:
                                failures.append("Astra request lost low verbosity or enabled unverified Fast mode")
                        if scenario.get("default_model"):
                            body = json.loads(request)
                            if body.get("model") != "gpt-6.2-sol" or body.get("reasoning", {}).get("effort") != "high":
                                failures.append("Default request did not use gpt-6.2-sol/high")
                            if not any(tool.get("name") == "recall" for tool in body.get("tools", [])):
                                failures.append("Default request lacked GC recall")
                        if "truncation" in json.loads(request):
                            failures.append("ChatGPT request included truncation")
                    if scenario.get("image_tools"):
                        body = json.loads(request)
                        calls = ([("view_image", {"path": "input.png"})] if number == 1 else
                                 [("generate_image", {"prompt": "make a revision", "output_path": "revision.png"})] if number == 2 else [])
                        if number == 2:
                            outputs = [item for item in body["input"] if item.get("type") == "function_call_output"]
                            if not any(part.get("type") == "input_image" for part in outputs[-1]["output"]):
                                failures.append("view_image did not supply pixels in the next real request")
                            if scenario.get("image_orientation"):
                                observed = json.loads(outputs[-1]["output"][0]["text"])["data"]
                                if observed.get("preview_resized") or (observed["preview"]["width"], observed["preview"]["height"]) != (2, 3):
                                    failures.append("image fixture was not oriented without resizing: %r" % observed)
                        if number == 3:
                            outputs = [item for item in body["input"] if item.get("type") == "function_call_output"]
                            if json.loads(outputs[-1]["output"]).get("code") != "credentials_required":
                                failures.append("missing image API key did not yield credentials_required")
                    if scenario.get("context_gc"):
                        calls = [("read_file", {"path": "gc.txt"})] if number <= 2 else [("list_files", {"path": "."})] if number <= 16 else []
                    if scenario.get("context_status"):
                        calls = [("list_files", {"path": "."})] if number <= 2 else []
                        if number == 2:
                            gates["advance"].wait(20)
                        if number == 3:
                            gates["finish"].wait(20)
                    output = [{"type": "function_call", "call_id": f"c{number}-{index}",
                               "name": name, "arguments": json.dumps(arguments)}
                              for index, (name, arguments) in enumerate(calls)]
                    if not output:
                        text = "Agent results received." if number == 3 else "Named agent reused."
                        if scenario.get("agents_retirement"):
                            text = "Named task retired after delivery."
                        if scenario.get("agents_write"):
                            text = "Agent changed a file."
                        if scenario.get("agents_tool"):
                            text = "Parent tool completed." if number == 2 else "Next turn works."
                        if scenario.get("context_gc"):
                            text = "GC turn complete." if number == 17 else "Next turn works."
                        if scenario.get("chatgpt"):
                            text = "ChatGPT reply." if number == 1 else "Next ChatGPT turn."
                        if scenario.get("image_tools"):
                            text = "Image input received; please configure OPENAI_API_KEY for generation."
                        if scenario.get("context_status"):
                            text = "Status turn complete."
                        if scenario.get("workspace_consent") == "noise":
                            text = "Approved workspace selected." if number == 3 else "Follow-up after approval works."
                        output = [{"type": "message", "status": "completed", "content": [
                            {"type": "output_text", "text": text}]}]
                input_tokens = 120000 if scenario.get("context_gc") else 10
                if scenario.get("context_status"):
                    input_tokens = 12000 if number == 1 else 42000
                result = {"id": "r", "model": "test", "status": "completed", "output": output,
                          "usage": {"input_tokens": input_tokens, "output_tokens": 5,
                                    "input_tokens_details": {"cached_tokens": 0}}}
                body = ("event: response.completed\ndata: " + json.dumps(
                    {"type": "response.completed", "response": result}) + "\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), AgentHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        extra_env.update(API_PROXY_PROVIDER="openai", API_PROXY_URL=f"http://127.0.0.1:{server.server_port}/v1/responses",
                         OPENAI_API_KEY="")
        if scenario.get("chatgpt"):
            config = os.path.join(workspace, "Library", "Application Support") if sys.platform == "darwin" else os.path.join(workspace, ".config")
            directory = os.path.join(config, "reagent")
            os.makedirs(directory, mode=0o700, exist_ok=True)
            credentials = os.path.join(directory, "chatgpt.json")
            with open(credentials, "w") as f:
                json.dump({"client_id": "oaiapp_tty", "sub": "tty-user", "email": "tty@example.com",
                           "access_token": "tty-access", "refresh_token": "tty-refresh",
                           "expires_at": int(time.time()) + 3600, "scope": "chatgpt.tokens.use.direct"}, f)
            os.chmod(credentials, 0o600)
            extra_env.update(API_PROXY_PROVIDER="", API_PROXY_URL="", REAGENT_OPENAI_AUTH="chatgpt",
                             REAGENT_OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}/v1")
    if scenario.get("retry"):
        class RetryHandler(http.server.BaseHTTPRequestHandler):
            attempts = 0

            def do_POST(self):
                self.rfile.read(int(self.headers["Content-Length"]))
                type(self).attempts += 1
                if type(self).attempts == 1:
                    self.send_response(503)
                    self.end_headers()
                    return
                result = {"id": "r", "model": "test", "status": "completed", "output": [
                    {"type": "message", "status": "completed", "content": [
                        {"type": "output_text", "text": "Hello after retry"}]}]}
                body = ("event: response.completed\ndata: " + json.dumps(
                    {"type": "response.completed", "response": result}) + "\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), RetryHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        extra_env.update(API_PROXY_PROVIDER="openai", API_PROXY_URL="http://127.0.0.1:%d/v1/responses" % server.server_port)
    if scenario.get("missing_editor"):
        extra_env["VISUAL"] = os.path.join(workspace, "missing-editor")
    editor_path = None
    if "editor" in scenario:
        editor_path = os.path.join(workspace, "tty-editor")
        with open(editor_path, "w", encoding="utf-8") as editor:
            editor.write(scenario["editor"])
        os.chmod(editor_path, 0o700)
        extra_env["VISUAL"] = editor_path
    if scenario.get("context_window"):
        extra_env["REAGENT_CONTEXT_WINDOW_TOKENS"] = str(scenario["context_window"])
    startup_argv = scenario.get("startup_argv")
    if scenario.get("mcp_consent"):
        server, origin, endpoint, mcp_calls = start_mcp_consent_fixture(
            workspace, failures, scenario.get("registered_read", False))
        extra_env.update(API_PROXY_PROVIDER="", API_PROXY_URL="", OPENAI_API_KEY="offline-fixture",
                         REAGENT_OPENAI_BASE_URL=origin + "/v1", NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
        startup_argv = ["chat", "--model", "gpt-6.1-sol", "--openai-auth", "key",
                        "--no-project-instructions", "--mcp", "local"]
    s = Session(binary, workspace, script_path, scenario.get("size", (24, 80)), extra_env, scenario.get("retry", False), scenario.get("agents", False), scenario.get("context_gc", False), scenario.get("chatgpt", False), scenario.get("login", False), scenario.get("default_model", False), scenario.get("run_prompt"), scenario.get("anthropic", False), scenario.get("fast", False), startup_argv=startup_argv, recap=scenario.get("recap", True), web_search=scenario.get("web_search", False), gemini=scenario.get("gemini", False))
    if scenario.get("mcp_consent"):
        s.mcp_endpoint = endpoint
    try:
        for index, step in enumerate(scenario["steps"]):
            kind, args = step[0], step[1:]
            if kind == "type":
                s.send(args[0])
            elif kind == "key":
                s.send(KEYS[args[0]])
            elif kind == "signal":
                os.kill(s.pid, args[0])
            elif kind == "paste":
                s.send("\x1b[200~" + args[0] + "\x1b[201~")
            elif kind == "wait":
                if not s.wait_for(args[0], args[1]):
                    failures.append("timed out waiting for %r" % args[0])
            elif kind == "mcp_calls":
                if len(mcp_calls) != args[0]:
                    failures.append(f"MCP HTTP tools/call count was {len(mcp_calls)}, expected {args[0]}")
            elif kind == "release":
                gates[args[0]].set()
            elif kind == "release_file":
                with open(os.path.join(workspace, args[0]), "w"):
                    pass
            elif kind == "stall_exec_timeout":
                started_path = os.path.join(workspace, "stall-started")
                if not os.path.exists(started_path):
                    failures.append("noisy exec did not publish its startup marker")
                    continue
                with open(started_path) as started:
                    child = json.load(started)
                deadline = child["time"] + 13
                terminated = os.path.join(workspace, "stall-terminated")
                # A file signal avoids both PTY reads and zombie-sensitive kill(pid, 0).
                while time.monotonic() < deadline:
                    if os.path.exists(terminated) and os.path.getsize(terminated):
                        with open(terminated) as marker:
                            elapsed = float(marker.read()) - child["time"]
                        if elapsed < 8:
                            failures.append("noisy exec terminated before its timeout: %.2fs" % elapsed)
                        print("  exec termination observed after %.2fs with PTY reads still stalled" % elapsed)
                        break
                    time.sleep(0.02)
                else:
                    failures.append("noisy exec did not terminate while PTY reads were stalled")
            elif kind == "refresh_picker":
                mark = len(s.raw)
                deadline = time.monotonic() + 5
                while time.monotonic() < deadline:
                    s.pump(0.05)
                    if b"\x1b[?2026h" in s.raw[mark:]:
                        if not any("Workspace consent" in row for row in s.term.screen()):
                            failures.append("background refresh erased the approval picker")
                        break
                else:
                    failures.append("no background display refresh observed during approval")
            elif kind == "animate":
                initial = indicator_line(s)
                deadline = time.monotonic() + args[0]
                while time.monotonic() < deadline:
                    s.pump(0.05)
                    current = indicator_line(s)
                    if initial and current and current[0] != initial[0] and current.split(" · ")[1:2] != initial.split(" · ")[1:2]:
                        show(s, "The same held operation advances its bubble and elapsed clock")
                        break
                else:
                    failures.append("held indicator did not animate its bubble and elapsed time")
            elif kind == "wait_regex":
                deadline = time.monotonic() + args[1]
                while time.monotonic() < deadline:
                    if any(re.search(args[0], line) for line in s.term.screen()):
                        break
                    s.pump(0.05)
                else:
                    failures.append("timed out waiting for screen pattern %r" % args[0])
            elif kind == "wait_absent":
                deadline = time.monotonic() + args[1]
                while time.monotonic() < deadline:
                    if not any(args[0] in line for line in s.term.screen()):
                        break
                    s.pump(0.05)
                else:
                    failures.append("transient screen text did not disappear: %r" % args[0])
            elif kind == "wait_status":
                if not s.wait_for(args[0], args[1], status=True):
                    failures.append("timed out waiting for the prompt status row")
            elif kind == "exit":
                deadline = time.monotonic() + args[2]
                while s.alive and time.monotonic() < deadline:
                    s.pump(0.05)
                if s.alive:
                    failures.append("reagent did not exit when expected")
                else:
                    pid, status = os.waitpid(s.pid, 0)
                    code = os.waitstatus_to_exitcode(status)
                    if code != args[0] or args[1] not in s.raw.decode("utf-8", "replace"):
                        failures.append(f"exit {code}, expected {args[0]} with {args[1]!r}")
            elif kind == "restart":
                if s.alive:
                    failures.append("cannot restart a process that has not exited")
                    break
                s.close()
                destination = workspace
                if args[0] == "alias":
                    destination = os.path.join(workspace, "workspace-alias")
                    os.symlink(workspace, destination)
                elif args[0] == "isolated":
                    destination = os.path.join(workspace, "isolated-workspace")
                    os.mkdir(destination)
                    subprocess.run(["git", "init", "-q", destination], check=True,
                                   env=dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull))
                s = Session(binary, destination, script_path, scenario.get("size", (24, 80)), extra_env, home=workspace)
            elif kind == "wait_check":
                deadline = time.monotonic() + 5
                while True:
                    error = CHECKS[args[0]](s, *args[1:])
                    if not error:
                        break
                    if time.monotonic() >= deadline:
                        failures.append(error)
                        break
                    s.pump(0.05)
            elif kind == "idle":
                s.pump(args[0])
            elif kind == "resize":
                s.resize(*args)
            elif kind == "show":
                show(s, args[0])
            elif kind == "expect":
                error = CHECKS[args[0]](s, *args[1:])
                if error:
                    failures.append(error)
            next_steps = scenario["steps"][index + 1:index + 2]
            expected_exit = next_steps and next_steps[0][0] == "exit"
            if not s.alive and kind != "exit" and not expected_exit and not scenario.get("login") and scenario.get("run_prompt") is None:
                failures.append("reagent exited during %r" % (step,))
                break
    finally:
        for gate in gates.values():
            gate.set()
        if scenario.get("stalled_exec") and os.path.exists(os.path.join(workspace, "stall-started")) and not os.path.exists(os.path.join(workspace, "stall-terminated")):
            with open(os.path.join(workspace, "stall-started")) as started:
                pid = json.load(started)["pid"]
            try:
                if os.getpgid(pid) == pid:
                    os.killpg(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        s.close()
        if script_path is not None: os.unlink(script_path)
        if consent_root is not None: consent_root.cleanup()
        if editor_path is not None: os.unlink(editor_path)
        if server is not None:
            server.shutdown()
            server.server_close()
    if "startup_argv" in scenario:
        after = session_checkpoints(workspace)
        sends_message = "startup_selected" in scenario
        expected_requests = len(startup_seeds) + int(sends_message)
        if len(startup_requests) != expected_requests:
            failures.append(f"startup made {len(startup_requests)} requests, expected {expected_requests}")
        for ordinal, request in enumerate(startup_requests, 1):
            if request.get("model") != "gpt-6.2-sol" or request.get("reasoning", {}).get("effort") != "high":
                failures.append(f"Startup request {ordinal} did not use gpt-6.2-sol/high")
        selected = scenario.get("startup_selected")
        if sends_message and selected is not None and len(startup_requests) == expected_requests:
            restored = json.dumps(startup_requests[-1].get("input", []))
            for ordinal, (_, prompt) in enumerate(startup_seeds):
                expected = ordinal == selected
                if (prompt in restored) != expected or (f"Seed answer {ordinal + 1}." in restored) != expected:
                    failures.append(f"startup restored the wrong history for seed {ordinal + 1}")
        if startup_seeds or not sends_message:
            if after.keys() != startup_before.keys():
                failures.append("startup selection created or removed a Session")
            if not sends_message and after != startup_before:
                failures.append("cancelled startup modified an existing checkpoint")
        elif len(after) != 1:
            failures.append("bare startup did not save exactly one resumable Session")
    if scenario.get("fast"):
        if len(fast_requests) != 3:
            failures.append("Fast commands did not produce exactly three ordinary requests")
        for request, tier in zip(fast_requests, [None, "priority", None]):
            if request.get("service_tier") != tier or (tier is None and "service_tier" in request):
                failures.append(f"Fast request service_tier differed: {request.get('service_tier')!r}, expected {tier!r}")
            if request.get("model") != "gpt-6.1-sol" or request.get("reasoning", {}).get("effort") != "medium":
                failures.append("Fast changed the model or reasoning effort")
    if scenario.get("live_stream"):
        if not stream_done.wait(5):
            failures.append("stream fixture did not settle after completion or interruption")
        events = trace_events(workspace)
        traced_requests = [event["data"]["request_body"] for event in events if event.get("type") == "api.attempt.started"]
        traced_bodies = [event["data"]["response_body"] for event in events if event.get("type") == "api.attempt.finished" and "response_body" in event.get("data", {})]
        if len(stream_requests) != 2:
            failures.append("live stream follow-up did not produce exactly two requests")
        if sorted(traced_requests) != sorted(stream_requests):
            failures.append("request trace bytes differed from the bytes received by the streaming fixture")
        expected_bodies = [body for ordinal, body in stream_bodies.items() if not (scenario.get("cancel_stream") and ordinal == 1)]
        if sorted(traced_bodies) != sorted(expected_bodies):
            failures.append("response trace bytes differed from the complete streaming fixture bytes")
        if len(stream_requests) == 2:
            followup = json.loads(stream_requests[1])
            accepted = json.dumps(followup.get("messages", followup.get("input", [])))
            if scenario.get("cancel_stream"):
                if "PREVIEW FIRST LINE" in accepted or "PREVIEW TAIL READY" in accepted:
                    failures.append("interrupted speculative text entered the next model request")
            elif json.dumps(stream_reply)[1:-1] not in accepted:
                failures.append("next request did not contain the complete accepted streamed reply")
    if scenario.get("exec_tail"):
        call_id = "tail-cancel" if scenario.get("cancel_tail") else "tail"
        outcomes = [event["data"]["outcome"] for event in trace_events(workspace)
                    if event.get("type") == "tool.finished" and event["data"].get("call_id") == call_id]
        if len(outcomes) != 1:
            failures.append("expected exactly one traced exec ToolOutcome, got %d" % len(outcomes))
        else:
            outcome = outcomes[0]
            if scenario.get("cancel_tail"):
                expected = [("CANCEL transient output\n", "")]
                steps = [outcome.get("data", {})]
                if outcome.get("code") != "cancelled":
                    failures.append("interrupted tail did not retain its cancelled ToolOutcome")
            else:
                expected = [(EXEC_TAIL_FIRST_STDOUT, "TAIL stderr partial-done\n"), ("CHAIN fresh output\n", "")]
                steps = outcome.get("data", {}).get("steps", [])
                if not outcome.get("ok"):
                    failures.append("incremental command fixture did not finish successfully")
            if len(steps) != len(expected):
                failures.append("tail trace lost a command's ordinary result data")
            for step, (stdout, stderr) in zip(steps, expected):
                for stream, text in (("stdout", stdout), ("stderr", stderr)):
                    if step.get(stream, "").encode() != text.encode():
                        failures.append("transient tail changed the traced %s bytes" % stream)
                    if step.get(stream + "_bytes_seen") != len(text.encode()) or step.get(stream + "_truncated"):
                        failures.append("transient tail changed %s capture byte counts or truncation" % stream)
    if scenario.get("stalled_exec"):
        outcomes = [event["data"]["outcome"] for event in trace_events(workspace)
                    if event.get("type") == "tool.finished" and event["data"].get("call_id") == "stalled"]
        if len(outcomes) != 1:
            failures.append("expected exactly one stalled exec ToolOutcome")
        else:
            outcome = outcomes[0]
            data = outcome.get("data", {})
            if outcome.get("ok") or outcome.get("code") != "timeout" or outcome.get("effect") != "unknown" or data.get("termination_reason") != "timeout":
                failures.append("stalled exec did not retain its timeout and uncertain effects")
            stdout = data.get("stdout", "")
            expected = "".join(f"STALLED output {number:04d} " + "x" * 90 + "\n" for number in range(len(stdout.splitlines())))
            if not stdout or stdout != expected or data.get("stderr") != "":
                failures.append("stalled terminal changed the exec output bytes")
            if data.get("stdout_bytes_seen") != len(stdout.encode()) or data.get("stdout_truncated") or data.get("stderr_bytes_seen") != 0 or data.get("stderr_truncated") or data.get("encoding_replaced"):
                failures.append("stalled terminal changed exec capture counts, truncation or encoding")
    if scenario.get("workspace_consent") == "small":
        outcomes = [event["data"]["outcome"] for event in trace_events(workspace)
                    if event.get("type") == "tool.finished" and event["data"].get("call_id") == "access"]
        if len(outcomes) != 1 or outcomes[0].get("ok") or outcomes[0].get("message") == "workspace access was not approved":
            failures.append("unavailable approval fabricated a human answer or lost its ToolOutcome: %r" % outcomes)
    if scenario.get("workspace_consent") == "deny":
        outcomes = {"first": [], "second": []}
        cache = os.path.join(workspace, "Library", "Caches") if sys.platform == "darwin" else os.path.join(workspace, ".cache")
        for directory, _, files in os.walk(os.path.join(cache, "reagent", "runs")):
            if "events.jsonl" not in files:
                continue
            with open(os.path.join(directory, "events.jsonl")) as trace:
                for line in trace:
                    record = json.loads(line)
                    data = record.get("data", {})
                    call_id = data.get("call_id")
                    if record.get("type") == "tool.finished" and data.get("name") == "request_workspace_access" and call_id in outcomes:
                        outcome = data["outcome"]
                        outcomes[call_id].append((outcome["ok"], outcome["code"]))
        if outcomes != {"first": [(False, "permission_denied")], "second": [(True, "ok")]}:
            failures.append("actual workspace ToolOutcomes did not prove first denial and successor approval: %r" % outcomes)
    try:
        bytes(s.raw).decode("utf-8")
    except UnicodeDecodeError as e:
        failures.append("the binary wrote invalid UTF-8 at byte %d (a write was cut short?)" % e.start)
    if any("^[" in line for line in s.term.screen()):
        failures.append("screen contains an echoed terminal escape (^[)")
    if s.term.unhandled:
        print("  note: sequences the emulator does not interpret: %s" % sorted(s.term.unhandled))
    return failures


def main():
    if len(sys.argv) < 2:
        print(__doc__.strip())
        return 2
    binary = os.path.abspath(sys.argv[1])
    names = sys.argv[2:] or list(SCENARIOS)
    unknown = [n for n in names if n not in SCENARIOS]
    if unknown:
        print("unknown scenarios: %s; known: %s" % (", ".join(unknown), ", ".join(SCENARIOS)))
        return 2
    failed = 0
    for name in names:
        print("● %s" % name)
        with tempfile.TemporaryDirectory(prefix="reagent-tty-" + name + "-") as workspace:
            if SCENARIOS[name].get("symlink_workspace"):
                target = os.path.join(workspace, "real")
                os.mkdir(target)
                alias = os.path.join(workspace, "alias")
                os.symlink(target, alias)
                workspace = alias
            # Rust canonicalizes --workspace; HOME must use the same spelling.
            workspace = os.path.realpath(workspace)
            env = dict(os.environ, HOME=workspace, XDG_CACHE_HOME=os.path.join(workspace, ".cache"),
                       GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
            subprocess.run(["git", "init", "-q", workspace], env=env, check=True)
            failures = run(binary, name, SCENARIOS[name], workspace)
        for failure in failures:
            print("  ✗ %s" % failure)
        print("  %s" % ("FAIL" if failures else "ok"))
        failed += bool(failures)
    print("%d of %d scenarios failed" % (failed, len(names)) if failed else "all %d scenarios passed" % len(names))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
