"""Plain-text views of results: one run turn by turn, and two runs side by side."""

import transcript

KINDS = transcript.KINDS


def size(n):
    if n is None:
        return "-"
    if isinstance(n, float) and n.is_integer():
        n = int(n)
    return f"{n / 1000:.1f}k" if abs(n) >= 1000 else str(round(n, 1) if isinstance(n, float) else n)


def money(v):
    return "-" if v is None else f"${v:.4f}"


def share(cached, total):
    return f"{100 * cached // total}%" if total else "-"


def totals(result):
    """A run's figures: the proxy's where it has them (they are the cost), the transcript's otherwise."""
    turns = result.get("turns") or []
    t = transcript.turn_totals(turns)
    usage = result.get("usage") or {}
    proxy = "error" not in usage and usage.get("requests") is not None
    if proxy:
        for key in ("requests", "input", "cached", "output", "reasoning"):
            t[key] = usage.get(key, 0)
    t["usd"] = usage.get("usd") if proxy else None
    t["wall"] = result.get("wall_secs")
    t["resolved"] = bool(result.get("resolved"))
    return t


def header(result):
    usage = result.get("usage") or {}
    source = "proxy" if "error" not in usage else "proxy unreadable: " + usage["error"]
    line = (f"{result.get('agent')}  {result.get('run_id')}  ({result.get('agent_version', '?')})  "
            f"{'RESOLVED' if result.get('resolved') else 'not resolved'}  wall {result.get('wall_secs')}s  [{source}]")
    for problem in result.get("problems") or []:
        line += "\n   problem: " + problem
    return line


def turn_header(n, turn):
    return (f"#{n:<3} in {size(turn['input']):>6} cached {share(turn['cached'], turn['input']):>4} "
            f"out {size(turn['output']):>6} (reasoning {size(turn['reasoning'])})")


def call_line(c):
    return f"{'  ' if c.get('nested') else ''}{c['kind']:<6} {c['name']} {c['summary']} [{size(c['bytes'])}]"


def show(result):
    lines = [header(result), f"challenge {result.get('challenge')}, raw transcript at {result.get('raw')}"]
    for n, turn in enumerate(result.get("turns") or [], 1):
        lines.append(turn_header(n, turn))
        lines += ["      " + call_line(c) for c in turn["calls"]]
        lines += ["      -- " + note for note in turn["notes"]]
    t = totals(result)
    lines.append(f"total: {t['requests']} requests, input {size(t['input'])} ({share(t['cached'], t['input'])} cached), "
                 f"output {size(t['output'])}, {money(t['usd'])}")
    g = result.get("grade") or {}
    lines.append(f"grade: exit {g.get('exit')} in {g.get('secs')}s" + ("" if g.get("applied", True) else ", change did not apply"))
    return "\n".join(lines)


TOTAL_ROWS = [("requests", "requests", str), ("input tokens", "input", size), ("cached share", None, None),
              ("output tokens", "output", size), ("  reasoning", "reasoning", size), ("cost (proxy)", "usd", money),
              ("resolved", "resolved", lambda v: "yes" if v else "no"), ("wall seconds", "wall", size),
              ("model tool calls", "calls", str), ("compactions, gc", "notes", str)]


def diff(a, b, turns=True):
    ta, tb = totals(a), totals(b)
    lines = ["A: " + header(a), "B: " + header(b), "", f"{'':<22}{'A ' + a['agent']:>14}{'B ' + b['agent']:>14}"]
    for label, key, fmt in TOTAL_ROWS:
        if key is None:
            lines.append(f"{label:<22}{share(ta['cached'], ta['input']):>14}{share(tb['cached'], tb['input']):>14}")
        else:
            lines.append(f"{label:<22}{fmt(ta[key]):>14}{fmt(tb[key]):>14}")
    lines.append(f"\n{'actions by kind':<22}{'A':>8}{'B':>8}{'A bytes':>10}{'B bytes':>10}")
    for kind in KINDS:
        lines.append(f"{kind:<22}{ta[kind]:>8}{tb[kind]:>8}{size(ta[kind + ' bytes']):>10}{size(tb[kind + ' bytes']):>10}")
    wa, wb = transcript.actions(a.get("turns") or []), transcript.actions(b.get("turns") or [])
    same = 0
    while same < min(len(wa), len(wb)) and (wa[same]["kind"], transcript.target(wa[same]["summary"])) == \
            (wb[same]["kind"], transcript.target(wb[same]["summary"])):
        same += 1
    lines.append(f"\nfirst divergence: the runs agree on {same} action(s)")
    for name, work in (("A", wa), ("B", wb)):
        lines.append(f"  {name} then: " + (call_line(work[same]).strip() if same < len(work) else "nothing more"))
    if turns:
        width = 60
        lines.append(f"\n{'A turns':<{width}} | B turns")
        ta_, tb_ = a.get("turns") or [], b.get("turns") or []
        for n in range(max(len(ta_), len(tb_))):
            left, right = column(ta_, n), column(tb_, n)
            for i in range(max(len(left), len(right))):
                l = left[i] if i < len(left) else ""
                r = right[i] if i < len(right) else ""
                lines.append(f"{l[:width]:<{width}} | {r[:width]}".rstrip())
    return "\n".join(lines)


def column(turns, n):
    if n >= len(turns):
        return []
    turn = turns[n]
    return [turn_header(n + 1, turn)] + ["  " + call_line(c) for c in turn["calls"]] + ["  -- " + note for note in turn["notes"]]


def latest(runs, agent):
    mine = [r for r in runs if r.get("agent") == agent]
    return mine[-1] if mine else None
