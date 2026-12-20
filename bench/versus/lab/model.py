"""Challenges and results as files: finding, reading and linting them. No Docker here."""

import glob
import json
import os
import re

import labtoml

BASES = ("python", "node", "rust")
ID = re.compile(r"^[a-z0-9][a-z0-9-]*$")
FIELDS = {"id", "category", "base", "test", "timeout_secs", "summary"}
DEFAULT_TIMEOUT, MAX_TIMEOUT = 900, 1800
AGENTS = ("reagent", "codex")
# Instructions files that the two agents read differently; a challenge must not depend on them.
AGENT_FILES = {"AGENTS.md", "CLAUDE.md", "AGENTS.override.md"}


class Challenge:
    def __init__(self, root, folder):
        self.folder = folder
        self.id = os.path.basename(folder)
        self.category = os.path.basename(os.path.dirname(folder))
        self.config, self.errors = {}, []
        try:
            self.config = labtoml.load_file(os.path.join(folder, "challenge.toml"))
        except FileNotFoundError:
            self.errors.append("challenge.toml is missing")
        except (labtoml.TomlError, UnicodeDecodeError) as exc:
            self.errors.append(f"challenge.toml does not parse: {exc}")

    @property
    def base(self):
        return self.config.get("base")

    @property
    def test(self):
        return self.config.get("test")

    @property
    def timeout(self):
        return self.config.get("timeout_secs", DEFAULT_TIMEOUT)

    @property
    def summary(self):
        return self.config.get("summary", "")

    def path(self, *parts):
        return os.path.join(self.folder, *parts)

    def hidden_files(self):
        """Paths under hidden/, relative to it, as laid over /work."""
        return files_under(self.path("hidden"))


def files_under(top):
    out = []
    for dirpath, dirnames, filenames in os.walk(top):
        dirnames.sort()
        for name in sorted(filenames):
            out.append(os.path.relpath(os.path.join(dirpath, name), top).replace(os.sep, "/"))
    return out


def challenges(root):
    """Every challenge folder, challenges/<category>/<id>/, sorted by id."""
    found = []
    for folder in glob.glob(os.path.join(root, "challenges", "*", "*")):
        if os.path.isdir(folder):
            found.append(Challenge(root, folder))
    return sorted(found, key=lambda c: (c.id, c.category))


def find_challenge(root, challenge_id):
    for c in challenges(root):
        if c.id == challenge_id:
            return c
    return None


def lint_challenge(c):
    """The problems of one challenge, as messages; none means it is well formed."""
    errors = list(c.errors)
    cfg = c.config
    for name in (c.id, c.category):
        if not ID.match(name):
            errors.append(f"folder name {name!r} is not lower-case a-z0-9-")
    if not c.errors:
        unknown = sorted(set(cfg) - FIELDS)
        if unknown:
            errors.append("unknown fields in challenge.toml: " + ", ".join(unknown))
        for field in ("id", "category", "base", "test", "summary"):
            if field not in cfg:
                errors.append(f"challenge.toml has no {field}")
            elif not isinstance(cfg[field], str) or not cfg[field].strip():
                errors.append(f"{field} must be a non-empty string")
        if isinstance(cfg.get("id"), str) and cfg["id"] != c.id:
            errors.append(f"id {cfg['id']!r} is not the folder name {c.id!r}")
        if isinstance(cfg.get("category"), str) and cfg["category"] != c.category:
            errors.append(f"category {cfg['category']!r} is not the parent folder {c.category!r}")
        if "base" in cfg and cfg["base"] not in BASES:
            errors.append(f"base {cfg['base']!r} is not one of {', '.join(BASES)}")
        timeout = cfg.get("timeout_secs", DEFAULT_TIMEOUT)
        if not isinstance(timeout, int) or isinstance(timeout, bool) or not 1 <= timeout <= MAX_TIMEOUT:
            errors.append(f"timeout_secs must be an integer from 1 to {MAX_TIMEOUT}")
        if isinstance(cfg.get("summary"), str) and "\n" in cfg["summary"].strip():
            errors.append("summary must be one line")
    prompt = read_text(c.path("prompt.md"))
    if prompt is None:
        errors.append("prompt.md is missing")
    elif not prompt.strip():
        errors.append("prompt.md is empty")
    repo_files = files_under(c.path("repo")) if os.path.isdir(c.path("repo")) else None
    if repo_files is None:
        errors.append("repo/ is missing")
    elif not repo_files:
        errors.append("repo/ has no files")
    else:
        for rel in repo_files:
            parts = rel.split("/")
            if ".git" in parts:
                errors.append("repo/ must not hold a .git; the lab gives it a fresh history")
                break
            if parts[-1] in AGENT_FILES:
                errors.append(f"repo/{rel}: the agents read instruction files differently; leave them out")
    if os.path.exists(c.path("hidden")) and not os.path.isdir(c.path("hidden")):
        errors.append("hidden must be a folder")
    patch = read_text(c.path("solution.patch"))
    if patch is None:
        errors.append("solution.patch is missing")
    elif not patch.strip():
        errors.append("solution.patch is empty")
    else:
        texts = {"prompt.md": prompt or ""}
        for rel in repo_files or []:
            texts["repo/" + rel] = read_text(c.path("repo", rel)) or ""
        for where in leaked_solution(patch, texts):
            errors.append(f"text of solution.patch appears in {where}")
    return errors


def read_text(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except (FileNotFoundError, IsADirectoryError):
        return None


def normalize(text):
    return "\n".join(" ".join(line.split()) for line in text.splitlines() if line.strip())


def added_blocks(patch):
    """Runs of added lines in a patch that are big enough to be the solution, not a common line."""
    blocks, current = [], []
    for line in patch.splitlines() + [""]:
        if line.startswith("+") and not line.startswith("+++"):
            current.append(line[1:])
            continue
        text = normalize("\n".join(current))
        if text.count("\n") >= 1 and len(re.sub(r"\s", "", text)) >= 40:
            blocks.append(text)
        current = []
    return blocks


def leaked_solution(patch, texts):
    """Files (by name) holding the patch itself or one of its added blocks."""
    whole = normalize(patch)
    blocks = added_blocks(patch)
    leaked = []
    for name, text in texts.items():
        flat = normalize(text)
        if (len(whole) >= 40 and whole in flat) or any(block in flat for block in blocks):
            leaked.append(name)
    return leaked


def result_files(root):
    return sorted(glob.glob(os.path.join(root, "results", "*", "*.json")))


def load_result(path):
    with open(path, encoding="utf-8") as f:
        result = json.load(f)
    result["_path"] = path
    return result


def runs_of(root, challenge_id):
    """All results of a challenge, oldest first: results/<id>/*.json."""
    out = []
    for path in glob.glob(os.path.join(root, "results", challenge_id, "*.json")):
        try:
            out.append(load_result(path))
        except (OSError, ValueError):
            continue
    return sorted(out, key=lambda r: (r.get("started", ""), r.get("run_id", "")))


def find_run(root, run_id):
    for path in glob.glob(os.path.join(root, "results", "*", run_id + ".json")):
        return load_result(path)
    return None


def lint_results(root):
    errors = []
    for path in result_files(root):
        rel = os.path.relpath(path, root)
        try:
            result = load_result(path)
        except (OSError, ValueError) as exc:
            errors.append(f"{rel}: does not parse: {exc}")
            continue
        if str(result.get("run_id")) + ".json" != os.path.basename(path):
            errors.append(f"{rel}: run_id {result.get('run_id')!r} is not the file name")
        if result.get("agent") not in AGENTS:
            errors.append(f"{rel}: agent {result.get('agent')!r} is not one of {', '.join(AGENTS)}")
    return errors
