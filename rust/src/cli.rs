use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::{self, Read, Write};

mod startup;

const TOP: &str = "re:agent: a small, readable agent harness\n\nusage:\n  reagent [chat flags]             start chat on a terminal\n  reagent --continue               resume this workspace's latest session\n  reagent --resume [ID]            choose a saved session, or resume by ID\n  reagent run  [flags] \"prompt\"    one task, then exit\n  reagent chat [flags]             a conversation, one turn per line\n  reagent serve [flags]            serve a Session's API on a Unix socket\n  reagent help [run|chat|serve|mcp|friction-export]  this text, or a command's flags\n  reagent mcp list                list locally configured MCP servers (no connection)\n  reagent mcp inspect NAME        connect and list a server's tools without invoking them\n  reagent friction-export [flags] export local friction reports to S3\n  reagent version                  the build's version\n  reagent login                    sign in with ChatGPT\n  reagent logout                   disconnect ChatGPT\n  reagent auth status              account, plan usage, expiry and models\n\nexamples:\n  reagent chat --workspace ./repo\n  reagent run --workspace ./repo \"Set the default timeout to 30s.\"\n  reagent run --workspace . --show-context \"Where is the budget?\" | jq .\n\nenvironment:\n  OPENAI_API_KEY, ANTHROPIC_API_KEY   credentials, read only for a live run\n  ANTHROPIC_AUTH_TOKEN                Anthropic credential sent as a bearer token,\n                                      for gateways; set it or ANTHROPIC_API_KEY, not both\n  GEMINI_API_KEY                     Gemini Interactions API credential\n  REAGENT_<VARIABLE>_COMMAND          shell command printing that credential instead, for\n                                      short-lived tokens; rerun once after a 401 (for example\n                                      REAGENT_ANTHROPIC_AUTH_TOKEN_COMMAND); not with the variable\n  REAGENT_KEY_COMMAND_TIMEOUT         credential command timeout in whole seconds, 1–3600 (default 30)\n  API_PROXY_URL, API_PROXY_PROVIDER   send that provider's requests to this full URL\n                                      instead, with no key; openai or anthropic\n  TYPESAFE_API_KEY                    router key for --auto or --git-do jev\n  REAGENT_MODEL                       default model\n  REAGENT_OPENAI_AUTH                 auto, key or chatgpt (--openai-auth overrides)\n  REAGENT_OPENAI_BASE_URL             inference API base URL (default https://api.openai.com/v1)\n  REAGENT_OPENAI_AUTH_ISSUER          OAuth issuer (default https://auth.openai.com)\n  REAGENT_ANTHROPIC_BASE_URL          Messages API base URL (default https://api.anthropic.com/v1)\n  REAGENT_OPENAI_MODEL_PREFIX,        put before catalog model ids sent to that base URL,\n  REAGENT_ANTHROPIC_MODEL_PREFIX      for gateways that rename models (e.g. openai/)\n  REAGENT_GEMINI_BASE_URL            Interactions API base URL (default https://generativelanguage.googleapis.com/v1beta)\n  REAGENT_JEV_BASE_URL                Jev API base URL (default https://api.typesafe.ai/v1)\n  REAGENT_RESPONSE_HEADER_TIMEOUT     header timeout in whole seconds, 1–3600 (default 600)\n  REAGENT_RESPONSE_IDLE_TIMEOUT       body-idle timeout in whole seconds, 1–3600 (default 300)\n  REAGENT_WORKSPACE_GIT_TIMEOUT       workspace-snapshot Git probe timeout in whole seconds, 1–3600 (default 2)\n  REAGENT_CONTEXT_WINDOW_TOKENS       positive testing window cap; saved across resume\n  REAGENT_CONTEXT_GC_AGE_STEPS        GC experiment: 0 disables, integer > 3 enables\n  REAGENT_CONTEXT_GC_CONSOLIDATE      GC experiment: true, false, 1 or 0; default false\n                                      experiments are exclusive and require --context-gc\n                                      empty is unset; validated on resume, saved settings win\n  NO_COLOR                            turn off styling\n";

const MCP_HELP: &str = "usage:\n  reagent mcp list           list local configuration without connecting\n  reagent mcp inspect NAME   connect and list tools without invoking them\n";

fn flags() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    vec![
        ("workspace", "DIR", "initial directory the tools may see", json!(".")),
        ("allow-workspace", "PATH", "preapprove an exact absolute workspace or prospective destination; repeatable", json!("")),
        ("mcp", "NAME", "enable discovery on a configured MCP server; repeatable", json!([])),
        ("provider", "NAME", "openai, anthropic or gemini; inferred from the model name when omitted", json!("")),
        ("openai-auth", "MODE", "auto, key or chatgpt; defaults to REAGENT_OPENAI_AUTH, then auto", json!("")),
        ("model", "NAME", "model to request; defaults to REAGENT_MODEL, then the provider's default", json!("")),
        ("reasoning-effort", "LEVEL", "reasoning effort to request; auto uses the catalog default for the model, empty omits the parameter", json!("auto")),
        ("scripted", "FILE", "replay model responses from a JSON script instead of calling a provider", json!("")),
        ("show-context", "", "print the request the first step would send, then exit", json!(false)),
        ("read-only", "", "withhold write and exec tools; only allow reading", json!(false)),
        ("plan", "", "start in plan mode; model edits and commands are refused", json!(false)),
        ("web-search", "", "let the model search the web with the provider's hosted search; off by default", json!(false)),
        ("auto", "", "opt in to TypeSafe routing (not Gemini); default fallback gpt-6.1-sol/medium", json!(false)),
        ("in-run-compact", "", "bounded compaction within a long run; default on, disable with --in-run-compact=false", json!(true)),
        ("context-gc", "", "lossless context GC with recall; default on except Gemini collection, disable with --context-gc=false", json!(true)),
        ("model-retry-window", "DURATION", "keep retrying transient model failures within this window (e.g. 12h); 0 disables", json!(0)),
        ("agents", "", "offer concurrent agents; default on except scripted replay, disable with --agents=false", json!(true)),
        ("agent-questions", "", "let child agents pause to ask their parent a question; off by default, ignored when agents are disabled", json!(false)),
        ("no-project-instructions", "", "do not load the workspace root's AGENTS.md", json!(false)),
        ("recap", "", "show the completed run's operation recap", json!(false)),
        ("report-friction", "", "offer a trace-only harness friction reporter; at most 10 reports per process", json!(false)),
        ("git-do", "MODE", "git_do mode: recipe (model names it), jev (classifier picks it), or off", json!("recipe")),
        ("prompt-file", "PATH", "read the prompt from this file, or - for stdin", json!("")),
        ("trace-file", "PATH", "write the trace here instead of the default cache location", json!("")),
        ("trace-dir", "DIR", "write each turn's trace under this directory", json!("")),
        ("resume", "[ID]", "resume by session ID, or choose a saved session on a terminal", json!("")),
        ("continue", "", "resume the latest saved session for the current workspace", json!(false)),
        ("max-steps", "N", "maximum model requests in one run (0 means unlimited)", json!(0)),
        ("max-tool-calls", "N", "maximum accepted tool calls in one run (0 means unlimited)", json!(0)),
        ("idle-exit", "DURATION", "close and exit after this long with no Run and no request", json!(600_000_000_000i64)),
    ]
}

fn help(command: &str) -> String {
    let mut out = if command == "serve" {
        "usage: reagent serve [flags]\n       reagent serve --resume ID\n\nOpens a Session, or resumes one, and serves its Session API as JSON lines on the\nUnix socket `socket` in the Session's private folder, printing one JSON line with\nthe Session ID and the socket once it listens. It exits after --idle-exit with no\nRun and no request, or on SIGINT or SIGTERM, cancelling any Run still going.\n".to_string()
    } else if command == "run" {
        "usage: reagent run [flags] \"prompt\"\n       reagent run [flags] --prompt-file PATH\n\nRuns one task to completion and exits. The reply goes to stdout; progress\nand tool activity go to stderr. The run summary always prints.\n--recap also shows the completed run's operation recap. Flags go before the prompt.\n".to_string()
    } else {
        "usage: reagent chat [flags]\n       reagent [flags]          on a terminal\n\nHolds a conversation, one turn per line typed. /help inside lists its commands.\n--continue resumes this workspace's latest session; --resume opens a picker.\n".to_string()
    };
    let mut groups = vec![
        (
            "Model",
            vec![
                "provider",
                "model",
                "reasoning-effort",
                "openai-auth",
                "auto",
            ],
        ),
        (
            "Authority",
            vec![
                "workspace",
                "allow-workspace",
                "read-only",
                "plan",
                "web-search",
            ],
        ),
        (
            "Input",
            if command == "run" {
                vec!["prompt-file", "no-project-instructions"]
            } else {
                vec!["no-project-instructions"]
            },
        ),
        (
            "Budgets",
            vec![
                "max-steps",
                "max-tool-calls",
                "model-retry-window",
                "in-run-compact",
                "context-gc",
                "agents",
                "agent-questions",
            ],
        ),
        ("Output", vec!["recap"]),
        (
            "Tracing",
            vec![
                if command == "run" {
                    "trace-file"
                } else {
                    "trace-dir"
                },
                "report-friction",
            ],
        ),
        ("Tools", vec!["git-do", "mcp"]),
    ];
    if command == "chat" {
        groups.push(("Resume", vec!["continue", "resume"]));
    }
    if command == "serve" {
        groups.push(("Serve", vec!["resume", "idle-exit"]));
    }
    groups.push((
        "Offline",
        if command == "run" {
            vec!["show-context", "scripted"]
        } else {
            vec!["scripted"]
        },
    ));
    let definitions = flags();
    let label = |name: &str| {
        let f = definitions.iter().find(|f| f.0 == name).unwrap();
        format!("--{}{}{}", name, if f.1.is_empty() { "" } else { " " }, f.1)
    };
    let width = groups
        .iter()
        .flat_map(|g| &g.1)
        .map(|n| label(n).len())
        .max()
        .unwrap();
    for (title, names) in groups {
        out.push_str(&format!("\n{title}\n"));
        for name in names {
            let f = definitions.iter().find(|f| f.0 == name).unwrap();
            let mut text = f.2.to_string();
            if let Some(default) = f.3.as_str() {
                if !default.is_empty() {
                    text.push_str(&format!(" (default {default})"));
                }
            }
            if name == "model-retry-window" {
                text.push_str(" (default 0s)");
            }
            if name == "idle-exit" {
                text.push_str(" (default 10m)");
            }
            let mut prefix = format!("  {:width$}  ", label(name));
            while !text.is_empty() {
                let limit = 80 - prefix.len();
                let cut = if text.len() <= limit {
                    text.len()
                } else {
                    text[..=limit]
                        .rfind(' ')
                        .filter(|n| *n > 0)
                        .unwrap_or(limit)
                };
                out.push_str(&prefix);
                out.push_str(&text[..cut]);
                out.push('\n');
                text = text[cut..].trim().to_string();
                prefix = " ".repeat(width + 4);
            }
        }
    }
    out
}

fn duration(raw: &str) -> Option<i64> {
    if raw == "0" {
        return Some(0);
    }
    let re = regex::Regex::new(r"([0-9]+(?:\.[0-9]*)?|\.[0-9]+)(ns|us|µs|μs|ms|s|m|h)").unwrap();
    let (negative, text) = if let Some(s) = raw.strip_prefix('-') {
        (true, s)
    } else {
        (false, raw.strip_prefix('+').unwrap_or(raw))
    };
    let mut end = 0;
    let mut ns = 0.0;
    for cap in re.captures_iter(text) {
        let m = cap.get(0)?;
        if m.start() != end {
            return None;
        }
        end = m.end();
        let scale = match &cap[2] {
            "ns" => 1.0,
            "us" | "µs" | "μs" => 1e3,
            "ms" => 1e6,
            "s" => 1e9,
            "m" => 60e9,
            "h" => 3600e9,
            _ => return None,
        };
        ns += cap[1].parse::<f64>().ok()? * scale;
    }
    if end != text.len() || end == 0 || ns > i64::MAX as f64 {
        return None;
    }
    Some((if negative { -ns } else { ns }) as i64)
}

fn parse(args: &[String]) -> Result<(Value, BTreeSet<String>, Vec<String>, bool), String> {
    let definitions = flags();
    let mut cfg = json!({"allow_workspaces":[]});
    for (name, _, _, default) in &definitions {
        cfg[name.replace('-', "_")] = default.clone();
    }
    let mut used = BTreeSet::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--" {
            return Ok((cfg, used, args[i + 1..].to_vec(), true));
        }
        if arg == "-" || !arg.starts_with('-') {
            break;
        }
        let flag = arg
            .strip_prefix("--")
            .or_else(|| arg.strip_prefix('-'))
            .unwrap();
        let (name, inline) = flag
            .split_once('=')
            .map(|(n, v)| (n, Some(v)))
            .unwrap_or((flag, None));
        if name == "h" || name == "help" {
            return Err("help".into());
        }
        if name.is_empty() || name.starts_with('-') {
            return Err(format!(
                "invalid flag name {}",
                serde_json::to_string(arg).unwrap()
            ));
        }
        let f = definitions
            .iter()
            .find(|f| f.0 == name)
            .ok_or_else(|| format!("unknown flag --{name}"))?;
        let expected = if f.3.is_boolean() {
            "a boolean (true or false)"
        } else if matches!(name, "model-retry-window" | "idle-exit") {
            "a duration (for example 30s or 12h)"
        } else if f.3.is_number() {
            "an integer"
        } else {
            "text"
        };
        let text = if let Some(v) = inline {
            v
        } else if f.3.is_boolean() {
            "true"
        } else if name == "resume" && args.get(i + 1).is_none_or(|arg| arg.starts_with('-')) {
            ""
        } else {
            i += 1;
            let next = args
                .get(i)
                .ok_or_else(|| format!("--{name} requires {expected}"))?;
            let flag_name = next.strip_prefix('-').unwrap_or("").trim_start_matches('-');
            if next.starts_with("--")
                || (next.starts_with('-')
                    && (definitions
                        .iter()
                        .any(|f| f.0 == flag_name.split('=').next().unwrap())
                        || matches!(flag_name, "h" | "help")))
            {
                return Err(format!("--{name} requires {expected}; use --{name}=VALUE for a value beginning with a flag"));
            }
            next
        };
        let value = if f.3.is_boolean() {
            match text {
                "true" | "TRUE" | "True" | "1" => Some(json!(true)),
                "false" | "FALSE" | "False" | "0" => Some(json!(false)),
                _ => None,
            }
        } else if matches!(name, "model-retry-window" | "idle-exit") {
            duration(text).map(Value::from)
        } else if f.3.is_number() {
            text.parse::<i64>().ok().map(Value::from)
        } else {
            Some(json!(text))
        }
        .ok_or_else(|| format!("--{name} expects {expected}"))?;
        if name == "allow-workspace" {
            cfg["allow_workspaces"]
                .as_array_mut()
                .unwrap()
                .push(value.clone());
        }
        if name == "mcp" {
            cfg["mcp"].as_array_mut().unwrap().push(value);
        } else {
            cfg[name.replace('-', "_")] = value;
        }
        used.insert(name.into());
        i += 1;
    }
    Ok((cfg, used, args[i..].to_vec(), false))
}

pub(crate) fn trim_bytes(bytes: &[u8]) -> &[u8] {
    let first = bytes.utf8_chunks().next().map_or("", |chunk| chunk.valid());
    let start = first.len() - first.trim_start().len();
    let bytes = &bytes[start..];
    let last = bytes.utf8_chunks().last();
    let trim = last
        .filter(|chunk| chunk.invalid().is_empty())
        .map_or(0, |chunk| {
            chunk.valid().len() - chunk.valid().trim_end().len()
        });
    &bytes[..bytes.len() - trim]
}

pub(crate) fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
pub(crate) fn yes(v: &Value, key: &str) -> bool {
    v[key].as_bool().unwrap_or(false)
}
pub(crate) fn number(v: &Value, key: &str) -> i64 {
    v[key].as_i64().unwrap_or(0)
}
fn usage(command: &str, message: &str) -> i32 {
    eprintln!("error: {message}\nreagent help {command} lists the flags");
    2
}
fn startup(message: &str) -> i32 {
    eprintln!("error: {message}");
    2
}

/// Main parses command flags and runs a task or conversation.
pub fn main(args: Vec<String>) -> i32 {
    main_input(args, None)
}

/// Main os preserves positional prompt bytes while parsing CLI syntax as text.
pub fn main_os(args: Vec<std::ffi::OsString>) -> i32 {
    use std::os::unix::ffi::OsStringExt;
    let raw: Vec<Vec<u8>> = args.into_iter().map(|arg| arg.into_vec()).collect();
    let args = raw
        .iter()
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect();
    main_input(args, Some(raw))
}

fn main_input(args: Vec<String>, raw_args: Option<Vec<Vec<u8>>>) -> i32 {
    let implicit_chat = startup::implicit_chat(&args);
    let command = if implicit_chat {
        "chat"
    } else if let Some(command) = args.first() {
        command.as_str()
    } else {
        eprint!("{TOP}");
        return 2;
    };
    match command {
        "--help" | "-h" => {
            print!("{TOP}");
            return 0;
        }
        "help" => {
            if args.len() == 1 {
                print!("{TOP}");
                return 0;
            }
            if args.len() == 2 && args[1] == "mcp" {
                print!("{MCP_HELP}");
                return 0;
            }
            if args.len() == 2 && args[1] == "friction-export" {
                print!("{}", crate::friction_export::HELP);
                return 0;
            }
            if args.len() == 2 && matches!(args[1].as_str(), "run" | "chat" | "serve") {
                print!("{}", help(&args[1]));
                return 0;
            }
            return usage(
                "help",
                "help takes an optional command: run, chat, serve, mcp or friction-export",
            );
        }
        "version" | "--version" => {
            println!(
                "reagent (devel) rust {}/{}",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            return 0;
        }
        "mcp" => {
            let result = match &args[1..] {
                [arg] if matches!(arg.as_str(), "--help" | "-h") => {
                    print!("{MCP_HELP}");
                    return 0;
                }
                [arg] if arg == "list" => crate::mcp::list(),
                [arg, alias] if arg == "inspect" => crate::mcp::inspect(alias),
                _ => {
                    return usage(
                        "mcp",
                        "expected reagent mcp list or reagent mcp inspect NAME",
                    )
                }
            };
            return match result {
                Ok(output) => {
                    print!("{output}");
                    0
                }
                Err(e) => startup(&e),
            };
        }
        "friction-export" => return crate::friction_export::command(&args[1..]),
        "run" | "chat" | "serve" => {}
        "login" | "logout" | "auth" => return crate::auth::command(&args),
        _ => {
            eprintln!("error: unknown command {command}");
            eprint!("{TOP}");
            return 2;
        }
    }
    let (mut cfg, used, positional, terminated) = match parse(&args[usize::from(!implicit_chat)..])
    {
        Ok(v) => v,
        Err(e) if e == "help" => {
            print!("{}", help(command));
            return 0;
        }
        Err(e) => return usage(command, &e),
    };
    if command == "run" && !terminated {
        for arg in &positional {
            if arg == "--" {
                break;
            }
            if arg.starts_with('-') && arg != "-" {
                let name = arg.trim_start_matches('-').split('=').next().unwrap();
                if matches!(name, "h" | "help") || flags().iter().any(|f| f.0 == name) {
                    return usage(command,&format!("--{name} comes after the prompt, where it would be read as prompt text; put flags before the prompt"));
                }
            }
        }
    }
    let joined = if let Some(raw) = raw_args.as_ref() {
        raw[args.len() - positional.len()..].join(&b' ')
    } else {
        positional.join(" ").into_bytes()
    };
    let mut prompt = trim_bytes(&joined).to_vec();
    let scripted = !text(&cfg, "scripted").is_empty();
    // Scripted replay cannot start live child sessions.
    if scripted && !used.contains("agents") {
        cfg["agents"] = json!(false);
    }
    let preview = yes(&cfg, "show_context");
    let continuing = yes(&cfg, "continue");
    let resume = used.contains("resume") || continuing;
    let bad = if command == "run" && used.contains("resume") {
        Some("--resume applies to chat only")
    } else if command == "run" && used.contains("continue") {
        Some("--continue applies to chat only")
    } else if command == "serve" && used.contains("continue") {
        Some("--continue applies to chat only")
    } else if command == "serve" && used.contains("resume") && text(&cfg, "resume").is_empty() {
        Some("serve --resume needs a Session ID")
    } else if command == "serve" && scripted {
        Some("serve keeps its socket beside its checkpoint, which --scripted replay never saves")
    } else if command == "serve" && (!prompt.is_empty() || !text(&cfg, "prompt_file").is_empty()) {
        Some("serve takes no prompt; send messages over its socket")
    } else if continuing && used.contains("resume") {
        Some("--continue and --resume are mutually exclusive")
    } else if command == "run" && prompt.is_empty() && text(&cfg, "prompt_file").is_empty() {
        Some("a prompt is required, as an argument or with --prompt-file")
    } else if command == "run" && !prompt.is_empty() && !text(&cfg, "prompt_file").is_empty() {
        Some("give the prompt as an argument or with --prompt-file, not both")
    } else if command == "chat" && (!prompt.is_empty() || !text(&cfg, "prompt_file").is_empty()) {
        Some("chat reads its turns from stdin and takes no prompt")
    } else if command != "run" && (preview || !text(&cfg, "trace_file").is_empty()) {
        Some("--show-context and --trace-file apply to run; chat writes one trace per turn")
    } else if command == "run" && !text(&cfg, "trace_dir").is_empty() {
        Some("--trace-dir applies to chat; run takes --trace-file")
    } else if number(&cfg, "model_retry_window") < 0 {
        Some("--model-retry-window must be nonnegative (0 disables overnight retry)")
    } else if number(&cfg, "model_retry_window") > 0 && (scripted || preview) {
        Some("--model-retry-window requires a live model request")
    } else if number(&cfg, "max_steps") < 0 || number(&cfg, "max_tool_calls") < 0 {
        Some("--max-steps and --max-tool-calls must be nonnegative (0 means unlimited)")
    } else if scripted && (!text(&cfg, "model").is_empty() || !text(&cfg, "provider").is_empty()) {
        Some("--scripted replays recorded responses, so it takes no --model or --provider")
    } else if yes(&cfg, "auto") && (scripted || preview) {
        Some("--auto cannot be combined with --scripted or --show-context")
    } else if scripted && yes(&cfg, "agents") {
        Some("--agents cannot be combined with --scripted")
    } else if scripted && preview {
        Some("--show-context previews a live request, so it cannot be combined with --scripted")
    } else {
        None
    };
    if let Some(e) = bad {
        return usage(command, e);
    }
    if resume {
        let selector = if continuing { "continue" } else { "resume" };
        if let Some(conflict) = used
            .iter()
            .filter(|name| {
                !matches!(
                    name.as_str(),
                    "resume"
                        | "continue"
                        | "recap"
                        | "trace-dir"
                        | "openai-auth"
                        | "idle-exit"
                        | "allow-workspace"
                        | "mcp"
                ) && !(continuing && name.as_str() == "workspace")
            })
            .last()
        {
            return usage(
                command,
                &format!("--{selector} cannot be combined with --{conflict}"),
            );
        }
        if continuing || text(&cfg, "resume").is_empty() {
            match startup::select_session(&cfg, continuing) {
                Ok(Some(id)) => cfg["resume"] = json!(id),
                Ok(None) => return 0,
                Err(error) => return startup(&error),
            }
        }
    }
    let mcp_servers: Vec<String> =
        serde_json::from_value(cfg.as_object_mut().unwrap().remove("mcp").unwrap()).unwrap();
    if !mcp_servers.is_empty() && (scripted || preview || yes(&cfg, "read_only")) {
        return usage(command, "--mcp needs a live, writable Session; it cannot be used with --scripted, --show-context, or --read-only");
    }
    if let Err(e) = crate::provider::validate_environment() {
        return startup(&e);
    }
    if let Err(e) = environment(&mut cfg, resume) {
        return startup(&e);
    }
    if resume {
        match crate::checkpoint::load(text(&cfg, "resume")) {
            Ok(saved) => {
                let local = cfg;
                cfg = saved["config"].clone();
                for k in [
                    "resume",
                    "recap",
                    "trace_dir",
                    "openai_auth",
                    "git_do",
                    "idle_exit",
                    // Grants are never saved; only this launch's explicit flags approve other roots.
                    "allow_workspaces",
                ] {
                    cfg[k] = local[k].clone();
                }
                cfg["restore"] = saved;
            }
            Err(e) => return startup(&e),
        }
    }
    if !text(&cfg, "prompt_file").is_empty() {
        let path = text(&cfg, "prompt_file");
        let raw = if path == "-" {
            let mut s = Vec::new();
            io::stdin().read_to_end(&mut s).map(|_| s)
        } else {
            std::fs::read(path)
        };
        let mut raw = match raw {
            Ok(v) => v,
            Err(e) => return startup(&format!("read prompt: {}", crate::errors::stable_io(&e))),
        };
        if raw.ends_with(b"\n") {
            raw.pop();
        }
        prompt = raw;
        if trim_bytes(&prompt).is_empty() {
            return startup(&format!("{path} contains no prompt"));
        }
    }
    let workspace = match crate::workspace::Workspace::open(text(&cfg, "workspace")) {
        Ok(w) => w,
        Err(e) => return startup(&e),
    };
    cfg["workspace"] = json!(workspace.root.to_string_lossy());
    match text(&cfg, "git_do") {
        "" | "off" | "recipe" => {}
        "jev" => {
            if std::env::var("TYPESAFE_API_KEY")
                .unwrap_or_default()
                .trim()
                .is_empty()
            {
                return usage(command, "--git-do jev needs TYPESAFE_API_KEY");
            }
        }
        _ => return usage(command, "--git-do must be recipe, jev or off"),
    }
    let mut approved = Vec::new();
    for path in cfg["allow_workspaces"].as_array().unwrap_or(&Vec::new()) {
        match crate::tools::destination(path.as_str().unwrap_or(""), true) {
            Ok((root, _)) => approved.push(json!(root.to_string_lossy())),
            Err(bad) => {
                return usage(
                    command,
                    &format!("--allow-workspace: {}", text(&bad, "message")),
                )
            }
        }
    }
    cfg["allow_workspaces"] = json!(approved);
    if !resume {
        cfg["project_instructions"] = Value::Null;
        if !yes(&cfg, "no_project_instructions") {
            match crate::workspace::project_instructions(text(&cfg, "workspace")) {
                Ok(v) => cfg["project_instructions"] = json!(v),
                Err(e) => eprintln!("warning: AGENTS.md skipped: {e}"),
            }
        }
    }
    if yes(&cfg, "auto")
        && text(&cfg, "provider").is_empty()
        && text(&cfg, "model").is_empty()
        && std::env::var("REAGENT_MODEL")
            .unwrap_or_default()
            .is_empty()
    {
        cfg["model"] = json!("gpt-6.1-sol");
        if !used.contains("reasoning-effort") {
            cfg["reasoning_effort"] = json!("medium")
        }
    }
    if !mcp_servers.is_empty()
        && (cfg["read_only"] == true || cfg["tool_free"] == true || cfg["provider"] == "scripted")
    {
        return usage(command, "--mcp needs a live, writable Session with tools");
    }
    let mcp = match crate::mcp::Discovery::open(&mcp_servers, &[], false) {
        Ok(mcp) => mcp,
        Err(e) => return startup(&e),
    };
    if let Err(e) = crate::provider::configure(&mut cfg) {
        if e.starts_with("unknown provider")
            || e.starts_with("unknown model")
            || e.contains("does not match")
            || e.contains("selects the")
        {
            return usage(command, &e);
        }
        return startup(&e);
    }
    if preview {
        match crate::run_loop::preview_bytes(&cfg, &prompt) {
            Ok(body) => {
                let output = body
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| crate::types::json_string(&body));
                if let Err(error) = writeln!(io::stdout().lock(), "{output}") {
                    eprintln!("error: write stdout: {}", crate::tool_exec::stable(&error));
                    return 1;
                }
                return 0;
            }
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        }
    }
    if yes(&cfg, "auto") && !resume {
        let info = crate::catalog::model_info(text(&cfg, "model"));
        let effort = text(&cfg, "reasoning_effort");
        let accepted = info["efforts"].as_array().is_some_and(|efforts| {
            if efforts.is_empty() {
                effort.is_empty()
            } else {
                efforts.iter().any(|e| e == effort)
            }
        });
        if info["context_window"].as_u64().unwrap_or(0) == 0
            || info["provider"] != cfg["provider"]
            || !accepted
        {
            return usage(command, "Auto fallback needs a catalog model with a known window and supported explicit effort");
        }
    }
    // A served Session has no terminal; its host shows what it does. Its socket lives in its
    // checkpoint folder, and its host reads its progress from the checkpoint, so it always saves.
    cfg["_display"] = json!(command != "serve");
    if command == "serve" {
        cfg["checkpoint_enabled"] = json!(true);
        if mcp.is_some() {
            cfg["_mcp_consent"] = json!(true);
        }
    }
    if command == "chat" {
        return crate::chat::run_with_mcp(cfg, mcp);
    }
    if let Some(mcp) = &mcp {
        eprintln!("{}", mcp.notice());
    }
    let api = match crate::session_api::open_resolved(cfg.clone(), None, mcp) {
        Ok(api) => api,
        Err(error) => return startup(&error.to_string()),
    };
    if command == "serve" {
        // Durations are parsed to nanoseconds, as Go's were.
        let idle = std::time::Duration::from_nanos(number(&cfg, "idle_exit").max(1) as u64);
        return match crate::session_socket::serve(api, idle) {
            Ok(()) => 0,
            Err(error) => startup(&error),
        };
    }
    let snapshot = api.get_snapshot().unwrap();
    cfg["session_id"] = json!(snapshot.session.session_id);
    crate::render::header(&cfg, false);
    if snapshot.auto.enabled {
        eprintln!("{}", snapshot.auto.data_sharing_notice);
    }
    let started = std::time::Instant::now();
    let plan_mode = if crate::run_loop::plan_requested(&String::from_utf8_lossy(&prompt)) {
        crate::session_api::PlanMode::On
    } else {
        crate::session_api::PlanMode::Keep
    };
    let guard = match crate::cancellation::install(&api.signal_config("run")) {
        Ok(guard) => guard,
        Err(error) => return startup(&error),
    };
    let command = match api.send_message("run", &prompt, plan_mode) {
        Ok(command) => command,
        Err(error) => return startup(&error.to_string()),
    };
    let run = command.run.expect("send_message reserves a Run");
    if let Err(error) = api.wait_run(&run) {
        return startup(&error.to_string());
    }
    drop(guard);
    let (result, display) = match api.cli_result(&run) {
        Ok(result) => result,
        Err(error) => return startup(&error.to_string()),
    };
    crate::render::result(&result, started.elapsed(), &cfg, &display, false);
    if let Err(error) = api.close() {
        return startup(&error.to_string());
    }
    if text(&result, "status") == "completed" {
        0
    } else {
        1
    }
}

fn environment(cfg: &mut Value, resume: bool) -> Result<(), String> {
    let raw = std::env::var("REAGENT_CONTEXT_WINDOW_TOKENS").unwrap_or_default();
    if !raw.is_empty() {
        let n = decimal(&raw)
            .filter(|n| *n > 0)
            .ok_or("REAGENT_CONTEXT_WINDOW_TOKENS must be a positive integer")?;
        cfg["context_window_tokens"] = json!(n)
    }
    let raw = std::env::var("REAGENT_CONTEXT_GC_AGE_STEPS").unwrap_or_default();
    let age = if raw.is_empty() {
        0
    } else {
        decimal(&raw)
            .filter(|n| (*n == 0 || *n > 3) && *n <= i32::MAX as i64)
            .ok_or("REAGENT_CONTEXT_GC_AGE_STEPS must be 0 or an integer greater than 3")?
    };
    cfg["context_gc_age_steps"] = json!(age);
    let raw = std::env::var("REAGENT_CONTEXT_GC_CONSOLIDATE").unwrap_or_default();
    let consolidate = match raw.as_str() {
        "" | "0" | "false" => false,
        "1" | "true" => true,
        _ => return Err("REAGENT_CONTEXT_GC_CONSOLIDATE must be true, false, 1 or 0".into()),
    };
    cfg["context_gc_consolidate"] = json!(consolidate);
    if age > 0 && consolidate {
        return Err("choose only one context GC experiment".into());
    }
    if !resume && (age > 0 || consolidate) && !yes(cfg, "context_gc") {
        return Err("context GC experiments require --context-gc".into());
    }
    Ok(())
}
fn decimal(raw: &str) -> Option<i64> {
    if raw.bytes().all(|b| b.is_ascii_digit()) {
        raw.parse().ok()
    } else {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_trimming_preserves_invalid_bytes_and_unicode_boundaries() {
        for (input, expected) in [
            (b" \t\r\n".as_slice(), b"".as_slice()),
            (b" \xe2\x80\x83hello\xe2\x80\x83 ", b"hello"),
            (b" \xe2\x80\x83\xff\xc0\x80\xe2\x80\x83 \r", b"\xff\xc0\x80"),
            (b"\xff hello \xfe", b"\xff hello \xfe"),
            (b" \xe2\x82", b"\xe2\x82"),
            (b"literal\xef\xbf\xbd ", b"literal\xef\xbf\xbd"),
        ] {
            assert_eq!(trim_bytes(input), expected);
        }
    }
    #[test]
    fn flag_boundaries() {
        let args = vec![
            "--read-only".into(),
            "--max-steps=3".into(),
            "hello".into(),
            "--plan".into(),
        ];
        let (c, _, p, _) = parse(&args).unwrap();
        assert!(yes(&c, "read_only"));
        assert_eq!(number(&c, "max_steps"), 3);
        assert_eq!(p, ["hello", "--plan"]);
        assert_eq!(duration("1h30m"), Some(5_400_000_000_000));
        assert_eq!(duration("1d"), None)
    }
    #[test]
    fn resume_accepts_an_optional_id_without_consuming_the_next_flag() {
        for (args, id, recap) in [
            (vec!["--resume"], "", false),
            (vec!["--resume", "--recap"], "", true),
            (
                vec!["--resume", "0123456789abcdef", "--recap"],
                "0123456789abcdef",
                true,
            ),
            (vec!["--resume=0123456789abcdef"], "0123456789abcdef", false),
        ] {
            let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
            let (cfg, used, positional, _) = parse(&args).unwrap();
            assert!(used.contains("resume"));
            assert_eq!(text(&cfg, "resume"), id);
            assert_eq!(yes(&cfg, "recap"), recap);
            assert!(positional.is_empty());
        }
    }
    #[test]
    fn help_wraps() {
        assert!(help("run")
            .split_once("\nModel\n")
            .unwrap()
            .1
            .lines()
            .all(|s| s.len() <= 80));
        assert!(help("chat").contains("--resume [ID]"));
    }
}
