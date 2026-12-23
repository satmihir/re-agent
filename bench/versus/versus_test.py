"""Offline tests of the versus bench. No Docker, no network beyond 127.0.0.1.

    python3 bench/versus/versus_test.py
"""

import http.server
import importlib.machinery
import importlib.util
import json
import os
import shutil
import sys
import tempfile
import threading
import unittest
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
TESTDATA = os.path.join(HERE, "testdata")
sys.path.insert(0, os.path.join(HERE, "lab"))

import labtoml  # noqa: E402
import model  # noqa: E402
import runner  # noqa: E402
import stub_model  # noqa: E402
import transcript  # noqa: E402
import views  # noqa: E402


def load_bench():
    """The `bench` script as a module (it has no .py name)."""
    loader = importlib.machinery.SourceFileLoader("bench_cli", os.path.join(HERE, "bench"))
    module = importlib.util.module_from_spec(importlib.util.spec_from_loader("bench_cli", loader))
    loader.exec_module(module)
    return module


bench = load_bench()


class Toml(unittest.TestCase):
    def test_the_subset_challenges_use(self):
        got = labtoml.Parser('''# comment
id = "a-b"   # trailing
timeout_secs = 1_800
on = true
test = """
python -m pytest \\
  -q"""
list = ["x", 'y',
        3]

[images]
python = "harness-lab/python:1"
''').parse()
        self.assertEqual((got["id"], got["timeout_secs"], got["on"]), ("a-b", 1800, True))
        self.assertEqual(got["test"], "python -m pytest -q")
        self.assertEqual(got["list"], ["x", "y", 3])
        self.assertEqual(got["images"]["python"], "harness-lab/python:1")

    def test_errors_are_raised(self):
        for bad in ('a = "open', "a = 1\na = 2", "a = 1 b"):
            with self.assertRaises(labtoml.TomlError):
                labtoml.Parser(bad).parse()


class Suite(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.root)
        shutil.copytree(os.path.join(HERE, "challenges", "examples"), os.path.join(self.root, "challenges", "examples"))

    def write(self, rel, text):
        path = os.path.join(self.root, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(text)

    def test_every_challenge_is_well_formed_and_the_suite_names_real_ones(self):
        found = model.challenges(HERE)
        self.assertEqual([(c.id, e) for c in found for e in model.lint_challenge(c)], [])
        ids = [c.id for c in found]
        self.assertEqual(len(ids), len(set(ids)))
        with open(os.path.join(HERE, "suite.txt")) as f:
            self.assertEqual([i for i in f.read().split() if i not in ids], [])
        self.assertIn(bench.SMOKE, ids)

    def test_fields_must_agree_with_folders(self):
        self.write("challenges/examples/py-word-count/challenge.toml",
                   'id = "other"\ncategory = "x"\nbase = "go"\ntest = "true"\ntimeout_secs = 4000\n'
                   'summary = "s"\nextra = 1\n')
        errors = " | ".join(model.lint_challenge(model.find_challenge(self.root, "py-word-count")))
        for expected in ("unknown fields", "not the folder name", "not the parent folder", "base 'go'", "timeout_secs"):
            self.assertIn(expected, errors)

    def test_solution_text_must_not_leak_into_the_prompt(self):
        with open(os.path.join(self.root, "challenges/examples/rust-rescale/solution.patch")) as f:
            patch = f.read()
        added = "\n".join(l[1:] for l in patch.splitlines() if l.startswith("+") and not l.startswith("+++"))
        self.write("challenges/examples/rust-rescale/prompt.md", "Hint:\n" + added + "\n")
        self.assertEqual(model.lint_challenge(model.find_challenge(self.root, "rust-rescale")),
                         ["text of solution.patch appears in prompt.md"])

    def test_instruction_files_are_refused(self):
        self.write("challenges/examples/py-word-count/repo/AGENTS.md", "be brief\n")
        self.assertIn("AGENTS.md", " | ".join(model.lint_challenge(model.find_challenge(self.root, "py-word-count"))))


class Transcripts(unittest.TestCase):
    """A real run of each agent on py-word-count, trimmed of its prompts."""

    def test_reagent_turns(self):
        turns = transcript.read_reagent(os.path.join(TESTDATA, "reagent-events.jsonl"))
        t = transcript.turn_totals(turns)
        self.assertEqual((t["requests"], t["input"], t["cached"], t["output"]), (6, 30966, 24887, 457))
        self.assertEqual([t[k] for k in transcript.KINDS], [2, 2, 2, 1, 0])
        self.assertEqual(turns[0]["calls"][0]["name"], "list_files")

    def test_codex_turns_with_code_mode_exec(self):
        turns = transcript.read_codex(os.path.join(TESTDATA, "codex-rollout.jsonl"))
        t = transcript.turn_totals(turns)
        self.assertEqual((t["requests"], t["input"], t["cached"], t["output"]), (4, 37914, 27825, 443))
        nested = [c for c in turns[2]["calls"] if c.get("nested")]
        self.assertEqual([c["kind"] for c in nested], ["read", "edit", "test"])
        # The exec's output is shared out among its nested calls, never more than the model received.
        self.assertLessEqual(sum(c["bytes"] for c in nested), turns[2]["calls"][0]["bytes"])

    def test_command_kinds(self):
        cases = {"python -m pytest -q": "test", "node --test": "test", "cargo test --offline -q": "test",
                 "sed -i s/a/b/ f.py": "edit", "cat > f.py <<EOF": "edit", "rg -n foo .": "search",
                 "git grep x": "search", "cat a.py && wc -l b.py": "read", "git diff": "read", "make": "other",
                 "echo hi > /dev/null": "other"}
        for command, kind in cases.items():
            self.assertEqual(transcript.command_kind(command), kind, command)


def result(agent, challenge, n, usd, wall, resolved=True, turns=(), refused=0):
    own = transcript.turn_totals(list(turns))
    return {"run_id": f"lab-{challenge}-{agent}-{n:08x}", "agent": agent, "challenge": challenge,
            "resolved": resolved, "wall_secs": wall, "started": f"2026-12-15T00:00:{n:02d}Z",
            "agent_version": agent + " test", "agent_exit": 0,
            "grade": {"exit": 0 if resolved else 1, "applied": True, "timed_out": False,
                      "output_tail": "" if resolved else "FAILED tests/test_a.py::test_x - assert 1 == 2\n1 failed, 2 passed"},
            "usage": {"requests": own["requests"] or 5, "refused": refused, "input": own["input"],
                      "cached": own["cached"], "output": own["output"], "reasoning": own["reasoning"], "usd": usd},
            "problems": [], "turns": list(turns)}


class Rounds(unittest.TestCase):
    """Totals over a round written to a throwaway bench folder."""

    def setUp(self):
        self.home, self.saved = tempfile.mkdtemp(), bench.HOME
        bench.HOME = self.home
        self.addCleanup(shutil.rmtree, self.home)
        self.addCleanup(setattr, bench, "HOME", self.saved)

    def round(self, name, results, agents=("reagent", "codex"), ids=("a", "b"), model_name="m"):
        builds = {a: {"version": a + " test"} for a in agents}
        bench.write_json(os.path.join(bench.round_dir(name), "round.json"),
                         {"name": name, "model": model_name, "effort": "medium", "repeat": 1, "ids": list(ids),
                          "agents": list(agents), "builds": builds, "suite_sha": "s", "created": "2026-12-15", "notes": []})
        for r in results:
            runner.write_result(os.path.join(bench.round_dir(name), "results", r["challenge"], r["run_id"] + ".json"), r)

    def test_totals_count_cost_over_solved_runs_and_name_the_failure(self):
        self.round("r1", [result("reagent", "a", 1, 0.10, 50), result("reagent", "b", 2, 0.30, 150, resolved=False),
                          result("codex", "a", 3, 0.20, 100), result("codex", "b", 4, 0.20, 100)])
        s = bench.summarize("r1")
        ours, theirs = s["sides"]["reagent"], s["sides"]["codex"]
        self.assertEqual((ours["solved"], ours["runs"], ours["usd_per_solve"]), (1, 2, 0.40))
        self.assertEqual((theirs["solved"], theirs["usd_per_solve"], theirs["wall_mean"]), (2, 0.20, 100))
        self.assertEqual((s["cheaper_on"], s["faster_on"], s["compared"]), (1, 1, 2))
        self.assertEqual(s["cost_ratio"][0], 2.0)
        self.assertTrue(s["complete"])
        self.assertEqual(s["unsolved"][0]["why"], "FAILED tests/test_a.py::test_x - assert 1 == 2")
        text = bench.report_text(s)
        self.assertIn("re:agent solved 1 of 2, Codex 2 of 2.", text)
        self.assertIn("costs 100% more than Codex", text)
        self.assertIn("re:agent is behind: it solves fewer and costs more per solve.", text)

    def test_a_run_the_proxy_refused_is_not_counted(self):
        self.round("r2", [result("reagent", "a", 1, 0.10, 50), result("reagent", "b", 2, 0.01, 5, refused=3),
                          result("codex", "a", 3, 0.20, 100), result("codex", "b", 4, 0.20, 100)])
        s = bench.summarize("r2")
        self.assertEqual((s["sides"]["reagent"]["runs"], s["sides"]["reagent"]["void"]), (1, 1))
        self.assertFalse(s["complete"])
        self.assertEqual(s["void"][0]["why"], "the proxy refused 3 request(s)")

    def test_a_run_that_could_not_reach_the_model_is_not_counted(self):
        lost = result("reagent", "b", 2, 0.0, 1, resolved=False)
        self.round("r4", [result("reagent", "a", 1, 0.10, 50), lost,
                          result("codex", "a", 3, 0.20, 100), result("codex", "b", 4, 0.20, 100)])
        ledger = os.path.join(bench.round_dir("r4"), "ledger", "ledger.jsonl")
        os.makedirs(os.path.dirname(ledger))
        with open(ledger, "w") as f:
            f.write(json.dumps({"run": lost["run_id"], "outcome": "upstream_error", "usd": 0}) + "\n")
            f.write(json.dumps({"run": "lab-a-codex-00000003", "outcome": "upstream_status", "usd": 0.2}) + "\n")
        s = bench.summarize("r4")
        self.assertEqual((s["sides"]["reagent"]["runs"], s["sides"]["codex"]["runs"]), (1, 2))
        self.assertEqual(s["unsolved"], [])
        self.assertIn("- 1 run: the model could not be reached: `lab-b-reagent-00000002`", bench.report_text(s))

    def test_one_side_can_come_from_another_round_of_the_same_model(self):
        self.round("both", [result("reagent", "a", 1, 0.3, 50), result("codex", "a", 2, 0.2, 100)], ids=("a",))
        self.round("ours", [result("reagent", "a", 3, 0.1, 40)], agents=("reagent",), ids=("a",))
        s = bench.summarize("ours", {"codex": "both"})
        self.assertEqual((s["sides"]["reagent"]["usd"], s["sides"]["codex"]["usd"]), (0.1, 0.2))
        self.assertIn("Codex's runs are those of round both", bench.report_text(s))
        self.round("other-model", [result("codex", "a", 4, 0.2, 100)], agents=("codex",), ids=("a",), model_name="n")
        with self.assertRaises(bench.BenchError):
            bench.summarize("ours", {"codex": "other-model"})

    def test_a_round_of_one_agent_is_named_after_that_agent_alone(self):
        spec = {"model": "m", "effort": "medium", "agents": ["reagent"], "builds": {"reagent": {"short": "abc1234"}}}
        self.assertTrue(bench.default_name(spec).endswith("-m-medium-abc1234"))
        spec = {**spec, "agents": ["reagent", "codex"],
                "builds": {**spec["builds"], "codex": {"version": "codex-cli 0.1.0"}}}
        self.assertTrue(bench.default_name(spec).endswith("-m-medium-abc1234-codex0.1.0"))

    def test_two_runs_side_by_side(self):
        ours = result("reagent", "a", 1, 0.0192, 10, turns=transcript.read_reagent(os.path.join(TESTDATA, "reagent-events.jsonl")))
        theirs = result("codex", "a", 2, 0.0274, 10, turns=transcript.read_codex(os.path.join(TESTDATA, "codex-rollout.jsonl")))
        self.round("r3", [ours, theirs], ids=("a",))
        back = model.runs_of(bench.round_dir("r3"), "a")
        self.assertEqual(back[1]["turns"], theirs["turns"])
        out = views.diff(views.latest(back, "reagent"), views.latest(back, "codex"))
        for expected in ("$0.0274", "37.9k", "first divergence", "A turns"):
            self.assertIn(expected, out)
        self.assertIn("total: 6 requests", views.show(back[0]))


class Agents(unittest.TestCase):
    def test_reagent_goes_through_the_proxy_with_no_budgets(self):
        args = runner.reagent_command({"model": "gpt-6.1-sol", "effort": "medium"}, "http://gw:1/run/r1")
        self.assertIn("API_PROXY_URL=http://gw:1/run/r1", args)
        self.assertIn("API_PROXY_PROVIDER=openai", args)
        self.assertEqual(args[args.index("--model") + 1], "gpt-6.1-sol")
        self.assertEqual(args[args.index("--max-steps") + 1], "0")

    def test_codex_gets_the_proxy_as_its_provider_and_no_project_doc(self):
        args = runner.codex_command({"model": "gpt-6.1-sol", "effort": "medium"}, "http://gw:1/run/r1", "do it")
        self.assertIn('model_providers.lab.base_url="http://gw:1/run/r1"', args)
        self.assertIn("project_doc_max_bytes=0", args)
        self.assertEqual(args[-1], "do it")

    def test_relay_reaches_the_stub_and_usage_is_read(self):
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), stub_model.Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        relay = runner.Relay("127.0.0.1", "127.0.0.1", server.server_address[1])
        self.addCleanup(relay.close)
        base = f"http://127.0.0.1:{relay.address[1]}"
        body = json.dumps({"model": "m", "input": [], "tools": [{"type": "function", "name": "exec_command"}]}).encode()
        request = urllib.request.Request(base + "/run/lab-t-codex-1/responses", data=body,
                                         headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(request, timeout=10) as response:
            stream = response.read().decode()
        self.assertIn("response.completed", stream)
        self.assertIn("exec_command", stream)
        usage = runner.compact_usage(runner.proxy_usage(base, "lab-t-codex-1", wait=0))
        self.assertEqual((usage["requests"], usage["input"], usage["output"]), (1, 1000, 20))


if __name__ == "__main__":
    unittest.main()
