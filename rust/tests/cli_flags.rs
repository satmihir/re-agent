use std::path::Path;
use std::process::{Command, Stdio};

fn reagent(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_reagent"));
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root)
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("NO_COLOR", "1")
        .current_dir(root)
        .stdin(Stdio::null());
    command
}

#[test]
fn missing_credentials_print_the_offline_advice_once() {
    for mode in ["run", "chat"] {
        for (provider, message) in [
            (
                "openai",
                "OPENAI_API_KEY is not set; run reagent login to use your ChatGPT plan",
            ),
            (
                "anthropic",
                "ANTHROPIC_API_KEY or ANTHROPIC_AUTH_TOKEN is not set",
            ),
        ] {
            let root = tempfile::tempdir().unwrap();
            let mut command = reagent(root.path());
            command.args([mode, "--provider", provider]);
            if mode == "run" {
                command.arg("task");
            }
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(2));
            assert!(output.stdout.is_empty());
            assert_eq!(
                String::from_utf8(output.stderr).unwrap(),
                format!("error: {message}; use --scripted or --show-context to work offline\n")
            );
        }
    }
}

#[test]
fn conflicting_anthropic_credentials_stop_only_live_anthropic_runs() {
    let conflict = "error: ANTHROPIC_API_KEY and ANTHROPIC_AUTH_TOKEN are both set; unset one (an empty value counts as unset)\n";
    let missing = "error: ANTHROPIC_API_KEY or ANTHROPIC_AUTH_TOKEN is not set; use --scripted or --show-context to work offline\n";
    for (key, token, expected) in [
        ("anthropic-key", "gateway-token", Some(conflict)),
        ("", "", Some(missing)),
        ("anthropic-key", "gateway-token", None),
    ] {
        let root = tempfile::tempdir().unwrap();
        let script = root.path().join("responses.json");
        std::fs::write(
            &script,
            r#"[{"blocks":[{"kind":"text","text":"offline reply"}]}]"#,
        )
        .unwrap();
        let live = || {
            let mut command = reagent(root.path());
            command
                .env("ANTHROPIC_API_KEY", key)
                .env("ANTHROPIC_AUTH_TOKEN", token)
                // Unroutable, so a run that passed credential checks cannot reach a provider.
                .env("REAGENT_ANTHROPIC_BASE_URL", "http://127.0.0.1:9/v1");
            command
        };
        if let Some(expected) = expected {
            let output = live()
                .args(["run", "--provider", "anthropic", "task"])
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2));
            assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
            continue;
        }
        let offline = [
            vec!["--show-context", "--provider", "anthropic"],
            vec!["--scripted", script.to_str().unwrap()],
        ];
        for flags in offline {
            let output = live().arg("run").args(&flags).arg("task").output().unwrap();
            assert!(
                output.status.success(),
                "{flags:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}

#[test]
fn failing_credential_commands_name_the_variable_but_never_their_output() {
    const VARIABLE: &str = "REAGENT_ANTHROPIC_API_KEY_COMMAND";
    for (command, expected) in [
        (
            "printf leaked-secret; exit 3",
            "REAGENT_ANTHROPIC_API_KEY_COMMAND failed with exit status 3",
        ),
        (
            "printf ' \\n'",
            "REAGENT_ANTHROPIC_API_KEY_COMMAND printed no credential",
        ),
        (
            "printf leaked-secret; echo $$ > pid; exec sleep 30",
            "REAGENT_ANTHROPIC_API_KEY_COMMAND did not finish within 1s",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        let output = reagent(root.path())
            .env(VARIABLE, command)
            .env("REAGENT_KEY_COMMAND_TIMEOUT", "1")
            .env("REAGENT_ANTHROPIC_BASE_URL", "http://127.0.0.1:9/v1")
            .args(["run", "--provider", "anthropic", "task"])
            .output()
            .unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
        assert!(!output.status.success(), "{command}");
        let printed =
            String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned();
        assert!(printed.contains(expected), "{command}: {printed}");
        assert!(!printed.contains("leaked-secret"), "{command}: {printed}");
        if command.contains("sleep") {
            let pid = std::fs::read_to_string(root.path().join("pid")).unwrap();
            let alive = Command::new("/bin/kill")
                .args(["-0", pid.trim()])
                .stderr(Stdio::null())
                .status()
                .unwrap();
            assert!(!alive.success(), "the timed-out command is still running");
        }
    }
}

#[test]
fn credential_commands_conflict_with_their_variable_and_never_run_offline() {
    let root = tempfile::tempdir().unwrap();
    let marker = root.path().join("ran");
    let command = format!("touch '{}'; printf token", marker.display());
    let output = reagent(root.path())
        .env("ANTHROPIC_API_KEY", "anthropic-key")
        .env("REAGENT_ANTHROPIC_API_KEY_COMMAND", &command)
        .args(["run", "--provider", "anthropic", "task"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: ANTHROPIC_API_KEY and REAGENT_ANTHROPIC_API_KEY_COMMAND are both set; unset one (an empty value counts as unset)\n"
    );
    let script = root.path().join("responses.json");
    std::fs::write(
        &script,
        r#"[{"blocks":[{"kind":"text","text":"offline reply"}]}]"#,
    )
    .unwrap();
    for flags in [
        vec!["--show-context", "--provider", "anthropic"],
        vec!["--scripted", script.to_str().unwrap()],
    ] {
        let output = reagent(root.path())
            .env("REAGENT_ANTHROPIC_API_KEY_COMMAND", &command)
            .arg("run")
            .args(&flags)
            .arg("task")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{flags:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert!(
        !marker.exists(),
        "an offline run ran the credential command"
    );
}

#[test]
fn workspace_grants_fail_before_preview_or_creating_destinations() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let sentinel = outside.join("sentinel");
    std::fs::write(&sentinel, b"unchanged\0\xff").unwrap();
    let absolute = |suffix: &str| root.path().join(suffix).to_string_lossy().into_owned();
    for (grant, message) in [
        (
            " ".into(),
            "workspace path must be a nonblank absolute path without NUL bytes",
        ),
        (
            "relative".into(),
            "workspace path must be a nonblank absolute path without NUL bytes",
        ),
        ("/".into(), "the filesystem root cannot be selected"),
        (
            absolute("outside/.env"),
            "workspace path must not contain parent traversal or withheld names",
        ),
        (
            absolute("outside/../outside"),
            "workspace path must not contain parent traversal or withheld names",
        ),
        (
            absolute("missing-parent/child"),
            "no such path in the workspace",
        ),
        (
            sentinel.to_string_lossy().into_owned(),
            "workspace is not a directory",
        ),
    ] {
        let output = reagent(root.path())
            .args(["run", "--show-context", "--allow-workspace", &grant, "task"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{grant}");
        assert!(output.stdout.is_empty(), "{grant}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("error: --allow-workspace: {message}\nreagent help run lists the flags\n"),
            "{grant}"
        );
    }
    assert_eq!(std::fs::read(sentinel).unwrap(), b"unchanged\0\xff");
    assert!(!root.path().join("cache").exists());
}

#[test]
fn valid_repeated_alias_and_prospective_grants_still_preview_offline() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let alias = root.path().join("alias");
    std::os::unix::fs::symlink(&outside, &alias).unwrap();
    let future = root.path().join("future");
    let mut command = reagent(root.path());
    command.args(["run", "--show-context"]);
    for path in [&outside, &outside, &alias, &future] {
        command.arg("--allow-workspace").arg(path);
    }
    let output = command.arg("task").output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert!(serde_json::from_slice::<serde_json::Value>(&output.stdout).is_ok());
    assert!(!future.exists());
    assert!(!root.path().join("cache").exists());
}

#[test]
fn retired_auto_flags_point_to_manual_controls_before_startup() {
    let root = tempfile::tempdir().unwrap();
    for command in [Some("run"), Some("chat"), Some("serve"), None] {
        for flag in ["--auto", "--auto=true", "--auto=false", "--auto="] {
            let output = reagent(root.path())
                .env("REAGENT_OPENAI_BASE_URL", "not a valid URL")
                .args(command)
                .arg(flag)
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2), "{command:?}: {flag}");
            assert!(output.stdout.is_empty());
            let mode = command.unwrap_or("chat");
            assert_eq!(
                String::from_utf8(output.stderr).unwrap(),
                format!("error: --auto was removed; use --model and --reasoning-effort to choose explicitly\nreagent help {mode} lists the flags\n"),
                "{command:?}: {flag}"
            );
        }
    }
    assert!(!root.path().join("cache").exists());
}

#[test]
fn retired_auto_flag_spelling_is_preserved_in_prompt_text() {
    let root = tempfile::tempdir().unwrap();
    for (args, prompt) in [
        (["explain", "--auto=false"], "explain --auto=false"),
        (["--", "--auto"], "--auto"),
        (["--", "--auto=false"], "--auto=false"),
    ] {
        let output = reagent(root.path())
            .args(["run", "--show-context"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty());
        assert!(String::from_utf8(output.stdout)
            .unwrap()
            .contains(&serde_json::to_string(prompt).unwrap()));
    }
}

#[test]
fn help_omits_retired_auto_controls_and_credentials() {
    let root = tempfile::tempdir().unwrap();
    for command in [None, Some("run"), Some("chat"), Some("serve")] {
        let output = reagent(root.path())
            .arg("help")
            .args(command)
            .output()
            .unwrap();
        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        for removed in [
            "--auto",
            "TypeSafe",
            "TYPESAFE_API_KEY",
            "REAGENT_JEV_BASE_URL",
        ] {
            assert!(!help.contains(removed), "{command:?}: {removed}");
        }
        if command.is_some() {
            assert!(help.contains("--model NAME"));
            assert!(help.contains("--reasoning-effort LEVEL"));
        }
    }
}

#[test]
fn default_model_and_effort_preview_and_explicit_overrides() {
    for (model_env, flags, model, effort) in [
        ("", vec![], "gpt-6.2-sol", "high"),
        ("", vec!["--provider", "openai"], "gpt-6.2-sol", "high"),
        ("", vec!["--model", "gpt-6.1-sol"], "gpt-6.1-sol", "high"),
        (
            "",
            vec!["--model", "gpt-6.1-terra"],
            "gpt-6.1-terra",
            "medium",
        ),
        ("", vec!["--model", "gpt-5.6-luna"], "gpt-5.6-luna", "low"),
        ("", vec!["--model", "gpt-5.6-terra"], "gpt-5.6-terra", "low"),
        ("", vec!["--reasoning-effort", "low"], "gpt-6.2-sol", "low"),
        ("", vec!["--reasoning-effort", ""], "gpt-6.2-sol", ""),
        ("gpt-6-luna", vec![], "gpt-6-luna", "medium"),
        (
            "gpt-6-luna",
            vec!["--model", "gpt-6.1-sol"],
            "gpt-6.1-sol",
            "high",
        ),
        (
            "",
            vec!["--model", "gpt-6.3-astra"],
            "gpt-6.3-astra",
            "medium",
        ),
        ("gpt-6.3-astra", vec![], "gpt-6.3-astra", "medium"),
        (
            "gpt-6.3-astra",
            vec!["--provider", "openai", "--reasoning-effort", "max"],
            "gpt-6.3-astra",
            "max",
        ),
        ("", vec!["--provider", "anthropic"], "claude-haiku-5-5", ""),
        (
            "",
            vec!["--model", "claude-fable-5-2"],
            "claude-fable-5-2",
            "",
        ),
        ("claude-fable-5-2", vec![], "claude-fable-5-2", ""),
        (
            "",
            vec!["--model", "claude-opus-5-6"],
            "claude-opus-5-6",
            "",
        ),
        (
            "",
            vec!["--model", "claude-sonnet-5-6"],
            "claude-sonnet-5-6",
            "",
        ),
        (
            "",
            vec!["--model", "claude-haiku-4-5"],
            "claude-haiku-4-5",
            "",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let output = reagent(root.path())
            .env("REAGENT_MODEL", model_env)
            .args(["run", "--show-context"])
            .args(&flags)
            .arg("task")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let request: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(request["model"], model, "{flags:?}");
        if model == "claude-haiku-5-5" {
            assert_eq!(request["output_config"]["effort"], "medium", "{flags:?}");
        }
        if model == "claude-fable-5-2" {
            assert_eq!(request["output_config"]["effort"], "high", "{flags:?}");
            assert_eq!(request["max_tokens"], 128_000, "{flags:?}");
            assert_eq!(request["thinking"]["type"], "adaptive", "{flags:?}");
        }
        if matches!(model, "claude-opus-5-6" | "claude-sonnet-5-6") {
            assert_eq!(request["output_config"]["effort"], "medium", "{flags:?}");
            assert!(request.get("speed").is_none(), "{flags:?}");
        }
        if model == "claude-haiku-4-5" {
            // Previews stay offline, so an unlisted model shows its documented limit.
            assert_eq!(request["max_tokens"], 64_000, "{flags:?}");
        }
        if model.starts_with("gpt-5.6-") {
            assert!(request.get("text").is_none(), "{flags:?}");
        }
        assert_eq!(
            request["reasoning"]["effort"].as_str().unwrap_or(""),
            effort,
            "{flags:?}"
        );
    }
}

#[test]
fn in_run_compaction_is_default_and_can_be_disabled() {
    for (flags, enabled) in [
        (vec![], true),
        (vec!["--in-run-compact=false"], false),
        (vec!["--in-run-compact"], true),
    ] {
        let root = tempfile::tempdir().unwrap();
        let script = root.path().join("responses.json");
        let trace = root.path().join("trace.jsonl");
        std::fs::write(
            &script,
            r#"[{"blocks":[{"kind":"text","text":"offline reply"}]}]"#,
        )
        .unwrap();
        let output = reagent(root.path())
            .args(["run", "--scripted"])
            .arg(script)
            .arg("--trace-file")
            .arg(&trace)
            .args(&flags)
            .arg("task")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"offline reply\n");
        let trace = std::fs::read_to_string(trace).unwrap();
        let started: serde_json::Value =
            serde_json::from_str(trace.lines().next().unwrap()).unwrap();
        assert_eq!(started["type"], "run.started");
        assert_eq!(started["data"]["in_run_compact"], enabled);
    }
}

#[test]
fn chat_saves_and_resumes_the_in_run_compaction_setting() {
    for (flags, enabled) in [
        (vec![], true),
        (vec!["--in-run-compact=false"], false),
        (vec!["--in-run-compact"], true),
    ] {
        let root = tempfile::tempdir().unwrap();
        let input = root.path().join("input");
        std::fs::write(&input, "/plan\n/exit\n").unwrap();
        let mut id = String::new();
        for resume in [false, true] {
            let mut command = reagent(root.path());
            command
                .env("OPENAI_API_KEY", "offline-key")
                .env("REAGENT_OPENAI_BASE_URL", "http://127.0.0.1:9/v1")
                .arg("chat")
                .stdin(std::fs::File::open(&input).unwrap());
            if resume {
                command.args(["--resume", &id]);
            } else {
                command.args(&flags);
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let sessions = root.path().join(if cfg!(target_os = "macos") {
                "Library/Caches/reagent/sessions"
            } else {
                "cache/reagent/sessions"
            });
            let session = std::fs::read_dir(sessions)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            id = session.file_name().unwrap().to_str().unwrap().into();
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(session.join("checkpoint.json")).unwrap())
                    .unwrap();
            assert_eq!(saved["state"]["in_run_compact"], enabled);
            assert_eq!(saved["state"]["plan"], !resume);
        }
    }
}

#[test]
fn context_gc_is_default_and_can_be_disabled() {
    for (flags, enabled) in [
        (vec![], true),
        (vec!["--context-gc=false"], false),
        (vec!["--context-gc"], true),
    ] {
        let root = tempfile::tempdir().unwrap();
        let output = reagent(root.path())
            .args(["run", "--show-context"])
            .args(&flags)
            .arg("task")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let request: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            request["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == "recall"),
            enabled
        );
    }
}

#[test]
fn agents_are_default_and_can_be_disabled() {
    for provider in ["openai", "anthropic"] {
        let root = tempfile::tempdir().unwrap();
        let mut default = Vec::new();
        for (flags, enabled) in [
            (vec![], true),
            (vec!["--agents=false"], false),
            (vec!["--agents"], true),
        ] {
            let output = reagent(root.path())
                .args(["run", "--show-context", "--provider", provider])
                .args(&flags)
                .arg("task")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let request: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            let tools = request["tools"].as_array().unwrap();
            for name in [
                "spawn", "send", "wait", "threads", "cancel", "dismiss", "reset",
            ] {
                assert_eq!(
                    tools.iter().any(|tool| tool["name"] == name),
                    enabled,
                    "{provider} {flags:?} {name}"
                );
            }
            if flags.is_empty() {
                default = output.stdout;
            } else if enabled {
                assert_eq!(output.stdout, default);
            }
        }
    }
}

#[test]
fn root_can_answer_agent_questions_only_when_enabled() {
    let root = tempfile::tempdir().unwrap();
    for (flags, agents, questions) in [
        (vec![], true, false),
        (vec!["--agent-questions=false"], true, false),
        (vec!["--agent-questions"], true, true),
        (vec!["--agents=false", "--agent-questions"], false, false),
    ] {
        let output = reagent(root.path())
            .args(["run", "--show-context"])
            .args(&flags)
            .arg("task")
            .output()
            .unwrap();
        assert!(output.status.success(), "{flags:?}: {:?}", output.stderr);
        let request: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let tools = request["tools"].as_array().unwrap();
        assert!(!tools.iter().any(|tool| tool["name"] == "ask_parent"));
        let send = tools.iter().find(|tool| tool["name"] == "send");
        assert_eq!(send.is_some(), agents, "{flags:?}");
        if let Some(send) = send {
            assert_eq!(
                send["parameters"]["properties"].get("reply_to").is_some(),
                questions,
                "{flags:?}"
            );
        }
    }
}

#[test]
fn scripted_replay_keeps_agents_disabled() {
    for mode in ["run", "chat"] {
        for flags in [
            vec![],
            vec!["--agents=false"],
            vec!["--agents"],
            vec!["--agent-questions"],
        ] {
            let root = tempfile::tempdir().unwrap();
            let script = root.path().join("responses.json");
            std::fs::write(
                &script,
                r#"[{"blocks":[{"kind":"text","text":"offline reply"}]}]"#,
            )
            .unwrap();
            let input = root.path().join("input");
            std::fs::write(&input, "task\n/exit\n").unwrap();
            let mut command = reagent(root.path());
            command
                .args([mode, "--scripted"])
                .arg(script)
                .args(&flags)
                .stdin(std::fs::File::open(input).unwrap());
            if mode == "run" {
                command.arg("task");
            }
            let output = command.output().unwrap();
            if flags == ["--agents"] {
                assert_eq!(output.status.code(), Some(2));
                assert!(String::from_utf8_lossy(&output.stderr)
                    .contains("--agents cannot be combined with --scripted"));
                continue;
            }
            assert!(
                output.status.success(),
                "{mode} {flags:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(String::from_utf8_lossy(&output.stdout).contains("offline reply"));
        }
    }
}
