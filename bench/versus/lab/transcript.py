"""A re:agent trace or a Codex rollout as a list of turns, one per model request.

Each turn has its input, cached and output tokens (reasoning included in output, as the API counts
them) and the tool calls its response made: tool name, kind (read, search, edit, test, other), a short
summary of the arguments and the bytes of the result. Codex's code-mode `exec` runs JavaScript that
calls other tools; those nested calls are listed under it, counted by their own kind, and share the
exec's output (what the model received) by the size of their own. Compactions and context GC passes
are noted on the turn where they happen.
"""

import glob
import json
import os
import re
import shlex

KINDS = ("read", "search", "edit", "test", "other")
SUMMARY_CHARS = 80
TOOL_KINDS = {"read_file": "read", "view_image": "read", "list_files": "search", "search_text": "search",
              "edit_file": "edit", "write_file": "edit", "delete_file": "edit", "apply_patch": "edit"}
TEST = re.compile(r"\b(pytest|py\.test|tox|nox|unittest|manage\.py test)\b|\bmake (test|check)\b|\bgo test\b"
                  r"|\bcargo (test|nextest)\b|\bnode (--test|test)\b|\bnpm (run )?test\b|\bnpx (jest|vitest|mocha)\b")
EDIT = re.compile(r"\bsed -i|\bperl -[a-z]*i|\bapply_patch\b|\bpatch -p|\btee\b|cat\s*>|(?<![0-9&])>>?\s*(?!/dev/null|&)[\w./-]+")
SEARCH = {"grep", "rg", "egrep", "fgrep", "ag", "ack", "find", "fd", "ls", "tree", "locate"}
READ = {"cat", "sed", "head", "tail", "nl", "less", "more", "wc", "awk", "file", "stat", "diff"}
GIT_READ = {"show", "diff", "log", "blame", "status"}


def command_starts(command):
    """Each command's name and first argument in a shell line, skipping VAR=value prefixes."""
    lexer = shlex.shlex(command, posix=True, punctuation_chars=";&|()")
    lexer.whitespace_split = True
    lexer.commenters = "#"
    try:
        words = list(lexer)
    except ValueError:
        words = command.split()
    starts, at_start = [], True
    for i, word in enumerate(words):
        if word in (";", "&", "&&", "|", "||", "(", ")"):
            at_start = True
        elif at_start and not re.match(r"^\w+=", word):
            starts.append((os.path.basename(word), words[i + 1] if i + 1 < len(words) else ""))
            at_start = False
    return starts


def command_kind(command):
    """What a shell command mostly does, judged by its text; tests and edits win over reading."""
    if TEST.search(command):
        return "test"
    if EDIT.search(command):
        return "edit"
    starts = command_starts(command)
    if any(name in SEARCH or (name, arg) == ("git", "grep") for name, arg in starts):
        return "search"
    if any(name in READ or (name == "git" and arg in GIT_READ) for name, arg in starts):
        return "read"
    return "other"


def shell_text(argv):
    """One command line from an argv, unwrapping `bash -lc SCRIPT`."""
    if len(argv) >= 3 and os.path.basename(argv[0]) in ("bash", "sh", "zsh") and argv[1] in ("-c", "-lc"):
        return argv[2]
    return shlex.join(argv)


def call(name, kind, summary, result_bytes=0, nested=False):
    c = {"name": name, "kind": kind, "summary": " ".join(summary.split())[:SUMMARY_CHARS], "bytes": result_bytes}
    if nested:
        c["nested"] = True
    return c


def reagent_call(name, arguments):
    try:
        args = json.loads(arguments) if isinstance(arguments, str) else arguments or {}
    except ValueError:
        args = {}
    if not isinstance(args, dict):
        args = {}
    if name == "exec":
        steps = [args, *(args.get("then") or [])]
        text = " && ".join(shell_text(step.get("argv") or []) for step in steps if isinstance(step, dict))
        return call(name, command_kind(text), text)
    if name == "search_text":
        return call(name, "search", f"{args.get('query', '')} in {args.get('path') or args.get('paths') or '.'}")
    summary = str(args.get("path", ""))
    if name == "read_file" and args.get("start_line"):
        summary += f":{args['start_line']}"
    return call(name, TOOL_KINDS.get(name, "other"), summary or json.dumps(args)[:SUMMARY_CHARS])


def read_reagent(path):
    """Turns from a re:agent trace: the root Run's requests, tool results and context events."""
    turns, calls = [], {}
    with open(path, encoding="utf-8", errors="replace") as f:
        lines = f.readlines()
    for line in lines:
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("agent_id"):
            continue
        kind, data = event.get("type"), event.get("data") or {}
        if kind == "model.accepted":
            usage = data.get("usage") or {}
            turn = {"input": usage.get("input_tokens", 0), "cached": usage.get("cached_input_tokens", 0),
                    "output": usage.get("output_tokens", 0), "reasoning": usage.get("reasoning_tokens", 0),
                    "calls": [], "notes": []}
            for block in data.get("blocks") or []:
                if block.get("kind") == "tool_call":
                    c = reagent_call(block["call"]["name"], block["call"].get("arguments"))
                    calls[block["call"]["call_id"]] = c
                    turn["calls"].append(c)
            turns.append(turn)
        elif kind == "model.failed":
            turns.append({"input": 0, "cached": 0, "output": 0, "reasoning": 0, "calls": [],
                          "notes": ["request failed: " + str(data.get("error"))[:80]]})
        elif kind == "tool.finished" and data.get("call_id") in calls:
            calls[data["call_id"]]["bytes"] = len(json.dumps(data.get("outcome"), separators=(",", ":"),
                                                             ensure_ascii=False).encode())
        elif kind == "compaction.finished" and turns:
            turns[-1]["notes"].append(f"compaction: {data.get('replaced_entries')} entries replaced by a summary")
        elif kind == "context.gc" and turns:
            turns[-1]["notes"].append(f"context gc: {len(data.get('dropped') or [])} results dropped, "
                                      f"{data.get('bytes_freed', 0)} bytes freed")
    return turns


def output_bytes(output):
    if isinstance(output, str):
        return len(output.encode())
    return sum(len((part.get("text") or "").encode()) for part in output or [] if isinstance(part, dict))


def codex_call(payload):
    name = payload.get("name") or payload.get("type")
    if payload["type"] == "custom_tool_call":
        text = payload.get("input") or ""
        if name == "apply_patch":
            files = re.findall(r"^\*\*\* (?:Update|Add|Delete) File: (.+)$", text, re.M)
            return call(name, "edit", " ".join(files))
        return call(name, "other", text)
    if payload["type"] == "local_shell_call":
        text = shell_text((payload.get("action") or {}).get("command") or [])
        return call("shell", command_kind(text), text)
    try:
        args = json.loads(payload.get("arguments") or "{}")
    except ValueError:
        args = {}
    if not isinstance(args, dict):
        args = {}
    command = args.get("cmd") or args.get("command")
    if command is not None:
        text = command if isinstance(command, str) else shell_text(command)
        return call(name, command_kind(text), text)
    return call(name, TOOL_KINDS.get(name, "other"), json.dumps(args)[:SUMMARY_CHARS])


def nested_call(item):
    """A tool call that Codex's code-mode exec made, from its item_completed event."""
    if item["type"] == "CommandExecution":
        text = shell_text(item.get("command") or [])
        out = item.get("aggregated_output") or (item.get("stdout") or "") + (item.get("stderr") or "")
        return call("exec_command", command_kind(text), text, len(out.encode()), nested=True)
    if item["type"] == "FileChange":
        changes = item.get("changes") or []
        # Codex 0.148 lists changes; 0.171 maps each path to its change.
        paths = list(changes) if isinstance(changes, dict) else \
            [c.get("path", "") for c in changes if isinstance(c, dict)]
        paths = [p[len("/work/"):] if p.startswith("/work/") else p for p in paths]
        return call("apply_patch", "edit", " ".join(paths), nested=True)
    return call(item["type"], "other", "", nested=True)


def share_output(received, nested):
    """Gives an exec's output, what the model received, to its nested calls by the size of their own output."""
    raw = sum(c["bytes"] for c in nested)
    for c in nested:
        c["bytes"] = received * c["bytes"] // raw if raw else received // len(nested)


def read_codex(path):
    """Turns from a Codex rollout: the calls since the last token count belong to this one."""
    turns, pending, calls, open_exec, open_exec_id, nested, total = [], [], {}, None, None, [], None
    notes = []
    with open(path, encoding="utf-8", errors="replace") as f:
        lines = f.readlines()
    for line in lines:
        try:
            entry = json.loads(line)
        except ValueError:
            continue
        payload = entry.get("payload") or {}
        kind = payload.get("type")
        if entry.get("type") == "response_item" and kind in ("function_call", "custom_tool_call", "local_shell_call"):
            c = codex_call(payload)
            calls[payload.get("call_id")] = c
            pending.append(c)
            open_exec = c if kind == "custom_tool_call" and c["name"] == "exec" else None
            open_exec_id, nested = payload.get("call_id"), []
        elif entry.get("type") == "response_item" and kind in ("function_call_output", "custom_tool_call_output"):
            if payload.get("call_id") in calls:
                calls[payload["call_id"]]["bytes"] = output_bytes(payload.get("output"))
            if open_exec is not None and payload.get("call_id") == open_exec_id:
                share_output(open_exec["bytes"], nested)
            open_exec = None
        elif kind == "item_completed" and open_exec is not None:
            item = payload.get("item") or {}
            if item.get("type") in ("CommandExecution", "FileChange", "McpToolCall", "WebSearch"):
                nested.append(nested_call(item))
                pending.append(nested[-1])
        elif entry.get("type") == "compacted" or kind == "context_compacted":
            if not notes or notes[-1] != "compaction":
                notes.append("compaction")
        elif kind == "token_count" and (payload.get("info") or {}).get("last_token_usage"):
            info = payload["info"]
            if info.get("total_token_usage") == total:
                continue  # A repeat of the last count, not a new request.
            total = info.get("total_token_usage")
            usage = info["last_token_usage"]
            turns.append({"input": usage.get("input_tokens", 0), "cached": usage.get("cached_input_tokens", 0),
                          "output": usage.get("output_tokens", 0), "reasoning": usage.get("reasoning_output_tokens", 0),
                          "calls": pending, "notes": notes})
            pending, notes = [], []
    if pending or notes:
        turns.append({"input": 0, "cached": 0, "output": 0, "reasoning": 0, "calls": pending,
                      "notes": notes + ["no token count after these calls"]})
    return turns


def codex_rollout(folder):
    """The rollout file under a copied CODEX_HOME, or None."""
    found = sorted(glob.glob(os.path.join(folder, "**", "rollout-*.jsonl"), recursive=True))
    return found[0] if found else None


def read_raw(agent, raw_dir):
    """Turns of one run from the raw folder the runner keeps."""
    if agent == "codex":
        rollout = codex_rollout(os.path.join(raw_dir, "codex-home"))
        return read_codex(rollout) if rollout else []
    path = os.path.join(raw_dir, "events.jsonl")
    return read_reagent(path) if os.path.exists(path) else []


def actions(turns):
    """The work a run did, in order: nested calls stand in for the code-mode exec that made them."""
    out = []
    for turn in turns:
        for i, c in enumerate(turn["calls"]):
            following = turn["calls"][i + 1] if i + 1 < len(turn["calls"]) else None
            if c["name"] == "exec" and not c.get("nested") and following and following.get("nested"):
                continue
            out.append(c)
    return out


def turn_totals(turns):
    """Token sums, call counts and counts and result bytes by kind, from the turns."""
    t = {k: sum(turn[k] for turn in turns) for k in ("input", "cached", "output", "reasoning")}
    t["requests"] = len(turns)
    t["calls"] = sum(1 for turn in turns for c in turn["calls"] if not c.get("nested"))
    t["notes"] = sum(len(turn["notes"]) for turn in turns)
    work = actions(turns)
    for kind in KINDS:
        t[kind] = sum(1 for c in work if c["kind"] == kind)
        t[kind + " bytes"] = sum(c["bytes"] for c in work if c["kind"] == kind)
    return t


def target(summary):
    """The first file-like token of a summary, for matching two runs' actions."""
    match = re.search(r"[\w./-]+\.\w+", summary)
    return os.path.basename(match.group(0)) if match else summary[:40]
