<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.png">
    <img src="assets/logo.png" alt="re:agent" width="320">
  </picture>
</h1>

<p align="center"><b>A coding agent built from first principles, and largely built by itself.</b></p>

<p align="center">
  <a href="https://github.com/satmihir/re-agent/actions/workflows/ci.yml"><img src="https://github.com/satmihir/re-agent/actions/workflows/ci.yml/badge.svg" alt="Build and tests"></a>
</p>

re:agent works on your code from the terminal. It reads the repository, edits
files, runs commands, and tells you what it did. Bring a ChatGPT plan, or an
OpenAI, Anthropic or Gemini API key. Everything it sends a model and gets
back is saved on your own disk.

It is also a Rust library. The agent is one crate that talks to providers over
plain HTTP, with no SDK or agent framework underneath, and the Session the
terminal drives is a public API you can [embed in your own program](#embed-it).

https://github.com/user-attachments/assets/b07fedbf-e1bb-458b-8a22-b34eae0b954f

One prompt, four agents, fifteen minutes: re:agent on GPT-6.2 Astra builds a
volcanic island in an empty folder, with the build sped up 47×.

## What you can do with it

- **Work on a repository by talking to it.** `reagent` opens a chat in the
  current folder, and `reagent run "…"` does one task and exits. `/review`
  reviews your branch, and `/diff` shows what the last turn changed.
- **Use the model you already pay for.** A ChatGPT plan, or an OpenAI,
  Anthropic or Gemini key. Switch model or reasoning effort mid-conversation
  and the history comes along.
- **Hand work to several agents at once.** It starts agents of its own for
  parts of a task and keeps named teammates around for follow-ups.
- **Leave it working.** It runs long commands in the background while you keep
  chatting, rides out provider outages on an unattended task, and reopens a
  conversation later with `reagent --continue`.
- **Stay in one conversation for hours.** It stops resending what later work
  has replaced and summarizes when the context fills.
- **Decide how much it may do.** Plan mode has it read and propose first,
  `--read-only` withholds writing and commands, and it asks before working
  outside the folder you gave it.
- **Bring your setup.** It reads your repository's `AGENTS.md` and the skills
  in `.agents/skills` and `.claude/skills`, the same files Codex and Claude
  Code use.
- **See exactly what happened.** Each run is one file holding every request
  and response, and `--show-context` prints a first request with no key and
  no network.
- **Put it inside your own program.** [Embed it](#embed-it) as a Rust library,
  or drive it from any language over a Unix socket.

## Quick start

You need [rustup](https://rustup.rs), on macOS or Linux.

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

By default, `run` and `chat` use OpenAI's Sol 6.2 (`gpt-6.2-sol`) at high
reasoning effort. Use `--model` or `REAGENT_MODEL` to choose a different model.

## Embed it

The terminal chat is built on the Session API, and your program can use the
same one. Add the crate:

```toml
[dependencies]
reagent = { git = "https://github.com/satmihir/re-agent" }
```

Open a Session, send it a message, and wait for the reply:

```rust
use reagent::session_api::{open_session, PlanMode, SessionOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let session = open_session(SessionOptions {
        workspace: "./your-repo".into(),
        ..SessionOptions::default()
    })?;
    let sent = session.send_message(
        "request-1",
        b"Find why the timeout test fails and fix it.",
        PlanMode::Keep,
    )?;
    let run = session.wait_run(&sent.run.expect("a message starts a Run"))?;
    if let Some(result) = run.result {
        println!("{}", String::from_utf8_lossy(&result.reply));
    }
    session.close()?;
    Ok(())
}
```

From there a host can give the model tools of its own, replace the
instructions, open a Session with no tools at all for plain conversation, show
a reply as it is written, read history while a Run is going, cancel a Run, and
resume a saved Session. `reagent serve` offers the same API as JSON lines on a
Unix socket, for a program in another language or another process.

[Covalent](https://github.com/satmihir/covalent), a voice and chat app you
host yourself, is built this way: every chat is a re:agent Session, and its
coding sessions are `reagent serve` processes. See
[the Session API](docs/reagent-session-api.md) for the full surface.

## Largely built by itself

re:agent is developed largely by re:agent, working on its own repository. A
milestone is written as a plan in [`docs/`](docs/). re:agent implements it,
runs the checks and opens the pull request, another agent reviews it, re:agent
fixes what the review found, and a human merges. Its own traces feed the next
plans: [one](docs/reagent-tool-fixes-plan.md) came from the places it worked
around its own tools.

The whole agent loop is one function, `Session::execute_submission` in
[`rust/src/run_loop.rs`](rust/src/run_loop.rs): build the request, get one
response, run the tools it asked for, append the results, repeat.

## Documentation

- [Using re:agent](docs/reagent-usage.md): chat commands, flags, resume,
  traces and settings.
- [Signing in with ChatGPT](docs/reagent-chatgpt-sign-in.md): plans, limits
  and signing in over SSH.
- [Tools and trust](docs/reagent-tools-and-trust.md): what it may touch, and
  moving between workspaces.
- [Auto routing](docs/reagent-auto-routing.md): letting a router pick the
  model and effort for each turn.
- [How it works](docs/reagent-overview.md): the code as it is today.
- [Building on it](docs/reagent-session-api.md): the Session API.
- [Development](docs/reagent-development.md): checks, and
  [`AGENTS.md`](AGENTS.md), the house rules for any agent working here.

re:agent is licensed under the [MIT License](LICENSE).
