"""Containers: proving a challenge, running an agent on it through the proxy, and grading a change.

Every container is made from the challenge's base image, labelled harness-lab=1 and removed when done.
Grading and checking containers have no network. Agent containers sit on an internal Docker network
(no route out); a relay in this process, bound to that network's gateway, forwards to the proxy, so
the agent reaches the proxy and nothing else.
"""

import datetime
import hashlib
import json
import os
import re
import secrets
import socket
import subprocess
import tempfile
import threading
import time
import urllib.parse
import urllib.request

import model
import transcript

EXCLUDES = "__pycache__/\\n*.pyc\\n.pytest_cache/\\ntarget/\\nnode_modules/\\n"
FRESH_HISTORY = ("cd /work && git init -q && printf '" + EXCLUDES + "' > .git/info/exclude && git add -A"
                 " && git -c user.name=lab -c user.email=lab@localhost commit -qm 'Challenge base'")
CODEX_HOME = "/root/.codex-lab"
OUTPUT_TAIL = 2000


class LabError(Exception):
    """Something in the lab, not the agent or the challenge, went wrong."""


def docker(*args, check=True, timeout=None, stdout=subprocess.PIPE, stderr=subprocess.PIPE):
    try:
        done = subprocess.run(["docker", *args], stdout=stdout, stderr=stderr, text=True, timeout=timeout,
                              stdin=subprocess.DEVNULL)
    except FileNotFoundError as exc:
        raise LabError("docker is not on PATH") from exc
    if check and done.returncode != 0:
        raise LabError(f"docker {' '.join(args[:3])} failed: {(done.stderr or '').strip()[-500:]}")
    return done


def image(cfg, base):
    tag = cfg["images"][base]
    if docker("image", "inspect", tag, check=False).returncode != 0:
        raise LabError(f"image {tag} is missing; build it with bench/versus/lab/images/build")
    return tag


def start(cfg, tag, name, network="none", mounts=()):
    args = ["run", "-d", "--init", "--label", "harness-lab=1", "--name", name, "--network", network,
            "--pids-limit", "4096"]
    if cfg.get("cpus"):
        args += ["--cpus", str(cfg["cpus"])]
    if cfg.get("memory"):
        args += ["--memory", str(cfg["memory"])]
    for host, inside in mounts:
        args += ["-v", f"{host}:{inside}:ro"]
    docker(*args, tag, "sleep", "infinity")


def remove(name):
    docker("rm", "-f", name, check=False)


def prepare_work(name, challenge):
    """/work holds repo/ with a history of one commit."""
    docker("cp", challenge.path("repo") + "/.", f"{name}:/work")
    docker("exec", name, "sh", "-c", FRESH_HISTORY)


def tail(text, n=OUTPUT_TAIL):
    return text if len(text) <= n else "..." + text[-n:]


def grade(cfg, challenge, patch_text, tag):
    """Applies a change to repo/ in a fresh container, drops what it did to hidden paths, lays hidden/
    over /work and runs the test. Returns exit, seconds, timed_out, applied and the output's tail."""
    name = f"lab-grade-{challenge.id}-{tag}-{secrets.token_hex(3)}"
    start(cfg, image(cfg, challenge.base), name)
    try:
        prepare_work(name, challenge)
        if patch_text.strip():
            with tempfile.NamedTemporaryFile("w", suffix=".patch", delete=False) as f:
                f.write(patch_text)
            try:
                docker("cp", f.name, f"{name}:/tmp/change.patch")
            finally:
                os.unlink(f.name)
            excludes = " ".join("--exclude=" + sh_quote(p) for p in challenge.hidden_files())
            applied = docker("exec", "-w", "/work", name, "sh", "-c",
                             f"git apply --binary --whitespace=nowarn {excludes} /tmp/change.patch", check=False)
            if applied.returncode != 0:
                return {"exit": None, "seconds": 0.0, "timed_out": False, "applied": False,
                        "output": tail(applied.stderr)}
        if os.path.isdir(challenge.path("hidden")) and challenge.hidden_files():
            docker("cp", challenge.path("hidden") + "/.", f"{name}:/work")
        started = time.time()
        limit = int(challenge.timeout)
        try:
            done = docker("exec", "-w", "/work", name, "timeout", "-k", "5", str(limit), "sh", "-c", challenge.test,
                          check=False, timeout=limit + 60, stderr=subprocess.STDOUT)
            code, output = done.returncode, done.stdout or ""
        except subprocess.TimeoutExpired as exc:
            code, output = 124, (exc.stdout or "") if isinstance(exc.stdout, str) else ""
        seconds = round(time.time() - started, 1)
        return {"exit": code, "seconds": seconds, "timed_out": code in (124, 137) and seconds >= limit,
                "applied": True, "output": tail(output)}
    finally:
        remove(name)


def sh_quote(text):
    return "'" + text.replace("'", "'\\''") + "'"


def check(cfg, challenge):
    """(ok, line): the test fails on repo/ and passes with solution.patch, both in time."""
    errors = model.lint_challenge(challenge)
    if errors:
        return False, "lint: " + "; ".join(errors)
    with open(challenge.path("solution.patch"), encoding="utf-8") as f:
        patch = f.read()
    results = {}

    def one(key, text):
        try:
            results[key] = grade(cfg, challenge, text, key)
        except LabError as exc:
            results[key] = {"error": str(exc)}

    threads = [threading.Thread(target=one, args=("unsolved", "")),
               threading.Thread(target=one, args=("solved", patch))]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    bare, fixed = results["unsolved"], results["solved"]
    for key, r in results.items():
        if "error" in r:
            return False, f"{key}: {r['error']}"
    problems = []
    if bare["timed_out"]:
        problems.append(f"the test ran past timeout_secs ({challenge.timeout}) on repo/")
    elif bare["exit"] == 0:
        problems.append("the test passes on repo/ without the solution")
    if not fixed["applied"]:
        problems.append("solution.patch does not apply: " + fixed["output"].strip()[-300:])
    elif fixed["timed_out"]:
        problems.append(f"the test ran past timeout_secs ({challenge.timeout}) with the solution")
    elif fixed["exit"] != 0:
        problems.append(f"the test fails with the solution (exit {fixed['exit']}): " + fixed["output"].strip()[-600:])
    line = (f"unsolved exit {bare['exit']} in {bare['seconds']}s, solved exit {fixed['exit']} in {fixed['seconds']}s")
    if problems:
        return False, line + "\n    " + "\n    ".join(problems)
    return True, line


# Reaching the proxy.

class Relay:
    """Forwards TCP from a local address to the proxy, one pair of threads per connection."""

    def __init__(self, bind_host, target_host, target_port):
        self.target = (target_host, target_port)
        self.server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.server.bind((bind_host, 0))
        self.server.listen(64)
        self.address = self.server.getsockname()
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            try:
                client, _ = self.server.accept()
            except OSError:
                return
            try:
                upstream = socket.create_connection(self.target, timeout=30)
                upstream.settimeout(None)
            except OSError:
                client.close()
                continue
            threading.Thread(target=connect, args=(client, upstream), daemon=True).start()

    def close(self):
        self.server.close()


def connect(client, upstream):
    """Pumps both ways until both sides are done, then closes both."""
    back = threading.Thread(target=pump, args=(upstream, client), daemon=True)
    back.start()
    pump(client, upstream)
    back.join()
    client.close()
    upstream.close()


def pump(source, sink):
    try:
        while True:
            data = source.recv(65536)
            if not data:
                break
            sink.sendall(data)
    except OSError:
        pass
    for s, how in ((sink, socket.SHUT_WR), (source, socket.SHUT_RD)):
        try:
            s.shutdown(how)
        except OSError:
            pass


def network_gateway(name):
    """The internal network's gateway on this host, making the network if it is not there yet."""
    found = docker("network", "inspect", name, "--format", "{{range .IPAM.Config}}{{.Gateway}} {{end}}", check=False)
    if found.returncode != 0:
        made = docker("network", "create", "--internal", "--label", "harness-lab=1", name, check=False)
        if made.returncode != 0 and "already exists" not in made.stderr:
            raise LabError(f"cannot make network {name}: {made.stderr.strip()}")
        found = docker("network", "inspect", name, "--format", "{{range .IPAM.Config}}{{.Gateway}} {{end}}")
    gateway = found.stdout.split()
    if not gateway:
        raise LabError(f"network {name} has no gateway")
    return gateway[0]


def container_proxy_url(url):
    """The proxy URL as a container on the default bridge sees it: localhost there is the container."""
    return re.sub(r"^(https?://)(localhost|127\.0\.0\.1)(?=[:/]|$)", r"\1host.docker.internal", url)


class ProxyRoute:
    """How containers reach the proxy for this process's runs: a network name and the base URL."""

    def __init__(self, cfg):
        proxy = cfg["proxy"].rstrip("/")
        self.relay = None
        if cfg.get("network"):
            parts = urllib.parse.urlsplit(proxy)
            gateway = network_gateway(cfg["network"])
            self.relay = Relay(gateway, parts.hostname, parts.port or 80)
            self.network = cfg["network"]
            self.base = f"http://{gateway}:{self.relay.address[1]}"
        else:
            self.network = "bridge"
            self.base = container_proxy_url(proxy)

    def close(self):
        if self.relay:
            self.relay.close()


def proxy_usage(proxy, run_id, wait=60):
    """The proxy's totals for one run, once nothing of it is in flight; or the error."""
    deadline = time.time() + wait
    while True:
        try:
            with urllib.request.urlopen(f"{proxy.rstrip('/')}/run/{run_id}/usage", timeout=30) as response:
                usage = json.load(response)
        except (OSError, ValueError) as exc:
            return {"error": str(exc)}
        if not usage.get("in_flight") or time.time() > deadline:
            return usage
        time.sleep(2)


def compact_usage(usage):
    """The proxy's totals for a run in the lab's terms: input is the whole prompt, cached the part read
    from the cache."""
    if "error" in usage:
        return {"error": usage["error"]}
    return {"requests": usage.get("requests", 0), "refused": usage.get("refused", 0),
            "input": usage.get("input_tokens", 0), "cached": usage.get("cached_input_tokens", 0),
            "output": usage.get("output_tokens", 0), "reasoning": usage.get("reasoning_tokens", 0),
            "usd": usage.get("usd", usage.get("cost_usd"))}


# Agents.

SHA_CACHE = {}


def sha256(path):
    if path not in SHA_CACHE:
        digest = hashlib.sha256()
        with open(path, "rb") as f:
            for block in iter(lambda: f.read(1 << 20), b""):
                digest.update(block)
        SHA_CACHE[path] = digest.hexdigest()
    return SHA_CACHE[path]


def agent_setup(cfg, agent):
    """Mounts, the binary to fingerprint and the version line, checked to exist."""
    if agent == "reagent":
        binary = os.path.expanduser(cfg["reagent"]["binary"])
        if not os.path.isfile(binary):
            raise LabError(f"re:agent binary {binary} is missing")
        return [(binary, "/usr/local/bin/reagent")], binary, cfg["reagent"]["version"]
    folder = os.path.expanduser(cfg["codex"]["dir"])
    binary = os.path.join(folder, "bin", "codex")
    if not os.path.isfile(binary):
        raise LabError(f"Codex build {folder} is missing")
    try:
        with open(os.path.join(folder, "codex-package.json")) as f:
            found = "codex " + json.load(f)["version"]
    except (OSError, ValueError, KeyError):
        found = None
    if found != cfg["codex"]["version"]:
        raise LabError(f"{folder} holds {found}, not {cfg['codex']['version']}")
    return [(folder, "/opt/codex")], binary, cfg["codex"]["version"]


def reagent_command(cfg, base_url):
    """Solo, with no step or tool-call budget, through the proxy's Responses endpoint."""
    return ["-e", "API_PROXY_URL=" + base_url, "-e", "API_PROXY_PROVIDER=openai", "-w", "/work", "NAME",
            "reagent", "run", "--agents=false", "--model", cfg["model"], "--reasoning-effort", cfg["effort"],
            "--workspace", "/work", "--max-steps", "0", "--max-tool-calls", "0",
            "--trace-file", "/tmp/events.jsonl", "--prompt-file", "/tmp/prompt.md"]


def codex_command(cfg, base_url, prompt):
    """codex exec through the proxy, without its own sandbox (the container is one), AGENTS.md or sub-agents."""
    args = ["codex", "exec", "--json", "--ignore-user-config", "--skip-git-repo-check",
            "--dangerously-bypass-approvals-and-sandbox", "-C", "/work", "-m", cfg["model"],
            "-c", "project_doc_max_bytes=0", "-c", f'model_catalog_json="{CODEX_HOME}/models.json"',
            "-c", 'model_provider="lab"', "-c", 'model_providers.lab.name="lab proxy"',
            "-c", f'model_providers.lab.base_url="{base_url}"', "-c", 'model_providers.lab.wire_api="responses"',
            "-c", f'model_reasoning_effort="{cfg["effort"]}"', "--", prompt]
    script = 'PATH=/opt/codex/bin:/opt/codex/codex-path:$PATH; export PATH; exec "$@"'
    return ["-e", "CODEX_HOME=" + CODEX_HOME, "-w", "/work", "NAME", "sh", "-c", script, "sh", *args]


def codex_catalog(cfg, path):
    """The model's entry from the model list of the pinned Codex, without multi_agent_version, so Codex
    has no sub-agent tools (re:agent runs solo too)."""
    with open(cfg["codex"]["catalog"]) as f:
        models = [m for m in json.load(f)["models"] if m.get("slug") == cfg["model"]]
    if not models:
        raise LabError(f"{cfg['model']} is not in {cfg['codex']['catalog']}")
    with open(path, "w") as f:
        json.dump({"models": [{**m, "multi_agent_version": None} for m in models]}, f)


def new_run_id(challenge_id, agent):
    return f"lab-{challenge_id}-{agent}-{secrets.token_hex(4)}"


def run_agent(cfg, root, challenge, agent, route, say=print):
    """One agent on one challenge, graded; writes and returns the result."""
    run_id = new_run_id(challenge.id, agent)
    raw = os.path.join(os.path.expanduser(cfg["raw_dir"]), run_id)
    os.makedirs(raw, exist_ok=True)
    mounts, binary, version = agent_setup(cfg, agent)
    with open(challenge.path("prompt.md"), encoding="utf-8") as f:
        prompt = f.read()
    # A line of its own per run: re:agent's prompt cache key is a hash that includes the first message,
    # so without it two runs of a challenge would share the provider's cache and the second would be
    # cheaper than a real first run. Codex's key is per session already; it gets the same line.
    prompt = prompt.rstrip("\n") + f"\n\n(run {run_id.rsplit('-', 1)[-1]})\n"
    with open(os.path.join(raw, "prompt.md"), "w", encoding="utf-8") as f:
        f.write(prompt)
    base_url = route.base + "/run/" + run_id
    name = run_id
    started_at = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    say(f"{run_id}: starting")
    start(cfg, image(cfg, challenge.base), name, network=route.network, mounts=mounts)
    try:
        prepare_work(name, challenge)
        docker("cp", os.path.join(raw, "prompt.md"), f"{name}:/tmp/prompt.md")
        if agent == "codex":
            codex_catalog(cfg, os.path.join(raw, "models.json"))
            docker("exec", name, "mkdir", "-p", CODEX_HOME)
            docker("cp", os.path.join(raw, "models.json"), f"{name}:{CODEX_HOME}/models.json")
            args = codex_command(cfg, base_url, prompt)
        else:
            args = reagent_command(cfg, base_url)
        args = ["exec", *[name if a == "NAME" else a for a in args]]
        limit = int(cfg.get("agent_timeout_secs", 1800))
        stdout_name = "events.jsonl" if agent == "codex" else "reply.md"
        began = time.time()
        with open(os.path.join(raw, stdout_name), "w") as out, open(os.path.join(raw, "progress.txt"), "w") as err:
            try:
                code = subprocess.run(["docker", *args], stdout=out, stderr=err, stdin=subprocess.DEVNULL,
                                      timeout=limit).returncode
            except subprocess.TimeoutExpired:
                code = "timeout"
                # Killing docker exec leaves the agent running inside; stop all but the container's init.
                docker("exec", name, "sh", "-c", "kill -9 -1", check=False)
        wall = round(time.time() - began, 1)
        if agent == "codex":
            docker("cp", f"{name}:{CODEX_HOME}", os.path.join(raw, "codex-home"), check=False)
        else:
            docker("cp", f"{name}:/tmp/events.jsonl", os.path.join(raw, "events.jsonl"), check=False)
        diff = docker("exec", "-w", "/work", name, "sh", "-c", "git add -A && git diff --cached --binary HEAD").stdout
    finally:
        remove(name)
    with open(os.path.join(raw, "patch.diff"), "w") as f:
        f.write(diff)
    meta = {"run_id": run_id, "agent": agent, "agent_version": version, "agent_sha256": sha256(binary),
            "started": started_at, "wall_secs": wall, "agent_exit": code}
    with open(os.path.join(raw, "run.json"), "w") as f:
        json.dump(meta, f, indent=1)
    say(f"{run_id}: agent exit {code} after {wall}s; grading")
    result = finish(cfg, root, challenge, raw, meta)
    usage = result["usage"]
    say(f"{run_id}: {'resolved' if result['resolved'] else 'not resolved'}, "
        f"{usage.get('requests', '?')} requests, ${usage.get('usd') or 0:.4f}")
    return result


def finish(cfg, root, challenge, raw, meta):
    """Grades the change a run left in its raw folder, reads the proxy's usage and the transcript, and
    writes the result. Needs no model: it can be done again from the raw folder."""
    with open(os.path.join(raw, "patch.diff")) as f:
        diff = f.read()
    graded = grade(cfg, challenge, diff, meta["agent"])
    usage = compact_usage(proxy_usage(cfg["proxy"], meta["run_id"]))
    with open(os.path.join(raw, "proxy-usage.json"), "w") as f:
        json.dump(usage, f, indent=2)
    problems = []
    try:
        turns = transcript.read_raw(meta["agent"], raw)
    except Exception as exc:  # A transcript the lab cannot read must not lose a paid run.
        turns = []
        problems.append(f"transcript unreadable: {type(exc).__name__}: {exc}")
    own = transcript.turn_totals(turns)
    if "error" in usage:
        problems.append("proxy usage unreadable: " + usage["error"])
    elif usage.get("refused"):
        problems.append(f"the proxy refused {usage['refused']} request(s)")
    if not turns and not problems:
        problems.append("no transcript")
    result = {
        "run_id": meta["run_id"], "challenge": challenge.id, "category": challenge.category,
        "base": challenge.base, "agent": meta["agent"], "agent_version": meta["agent_version"],
        "agent_sha256": meta["agent_sha256"], "model": cfg["model"], "effort": cfg["effort"],
        "started": meta["started"],
        "resolved": bool(graded["applied"] and graded["exit"] == 0 and not graded["timed_out"]),
        "wall_secs": meta["wall_secs"], "agent_exit": meta["agent_exit"],
        "grade": {"exit": graded["exit"], "secs": graded["seconds"], "applied": graded["applied"],
                  "timed_out": graded["timed_out"], "output_tail": graded["output"]},
        "patch_lines": diff.count("\n"),
        "usage": usage,
        "agent_usage": {k: own[k] for k in ("requests", "input", "cached", "output", "reasoning")},
        "problems": problems, "raw": raw, "turns": turns,
    }
    out = os.path.join(root, "results", challenge.id)
    os.makedirs(out, exist_ok=True)
    write_result(os.path.join(out, meta["run_id"] + ".json"), result)
    return result


def write_result(path, result):
    """Pretty at the top, one line per turn, so a result reads and diffs well and stays small."""
    head = {k: v for k, v in result.items() if k != "turns" and not k.startswith("_")}
    text = json.dumps(head, indent=1)[:-2]
    turns = ",\n".join("  " + json.dumps(t, separators=(",", ":")) for t in result.get("turns", []))
    text += ',\n "turns": [\n' + turns + ("\n ]\n}\n" if turns else " ]\n}\n").lstrip(" ")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
