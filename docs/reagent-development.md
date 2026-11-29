# Development

```bash
make check    # cargo fmt --check and cargo test, offline, with no keys
make live     # two real API round trips, one per provider; reads .env (or main checkout's .env from a worktree); spends tokens
make tty-check  # build ./reagent and drive the chat in a pseudo-terminal; offline, needs python3
```

GitHub Actions runs the offline Python bench tests, and formats, builds and
tests the Rust implementation on Linux and macOS, on pushes to `main` and on
pull requests.

A test that reaches the internet is a bug. For evaluated repository changes,
use the optional [discovery and offline comparison procedure](reagent-requirement-discovery.md)
and [tests-first review workflow](reagent-task-workflow.md). Neither runs
untrusted candidate code. [`AGENTS.md`](../AGENTS.md) holds the
house rules for any agent working here, re:agent included.

**Not yet:** retrieval and a sandbox.
A completed run means the model gave a final answer, not that the task was
done right. See the [autonomous tasks plan](reagent-autonomous-tasks-plan.md)
for proposed longer-task capabilities.
