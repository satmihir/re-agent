use reagent::session_api::{
    open_session, resume_session, CommandInfo, CommandState, PlanMode, ReasoningEffort, RunResult,
    SessionApi, SessionChange, SessionLifecycle, SessionOptions,
};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Barrier,
    },
    time::{Duration, Instant},
};

fn bounded<T: Send + 'static>(operation: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(operation());
    });
    rx.recv_timeout(Duration::from_secs(30))
        .expect("Session observation or control did not settle")
}

fn text(text: &str) -> Value {
    json!({"blocks":[{"kind":"text","text":text}]})
}

fn write(path: &str) -> Value {
    json!({"blocks":[{"kind":"tool_call","call":{"call_id":path,"name":"write_file",
        "arguments":json!({"path":path,"content":"written"}).to_string()}}]})
}

fn scripted(responses: Value, read_only: bool) -> (tempfile::TempDir, SessionApi) {
    let root = tempfile::tempdir().unwrap();
    let script = root.path().join("script.json");
    std::fs::write(&script, responses.to_string()).unwrap();
    let api = open_session(SessionOptions {
        workspace: root.path().into(),
        scripted: Some(script),
        agents: false,
        checkpoint: false,
        read_only,
        ..Default::default()
    })
    .unwrap();
    (root, api)
}

fn change_at(api: &SessionApi, id: &str, revision: u64, change: SessionChange) -> CommandInfo {
    let receipt = api.change_session(id, revision, change).unwrap();
    assert!(receipt.run.is_none());
    let observer = api.clone();
    let id = id.to_owned();
    let receipt = bounded(move || observer.wait_command(&id)).unwrap();
    assert!(receipt.run.is_none());
    assert_ne!(receipt.state, CommandState::Pending);
    receipt
}

fn change(api: &SessionApi, id: &str, change: SessionChange) -> CommandInfo {
    change_at(api, id, api.get_snapshot().unwrap().revision, change)
}

fn applied(api: &SessionApi, id: &str, operation: SessionChange) {
    let receipt = change(api, id, operation);
    assert_eq!(receipt.state, CommandState::Applied, "{receipt:?}");
    assert!(receipt.reason.is_none());
    let snapshot = api.get_snapshot().unwrap();
    assert!(snapshot.active_control_request_id.is_none());
    assert!(snapshot.active_conversation_run.is_none());
    assert!(snapshot.live_runs.is_empty());
    assert!(snapshot.pending_request_ids.is_empty());
    assert_eq!(snapshot.lifecycle, SessionLifecycle::Idle);
}

fn run(api: &SessionApi, id: &str) -> RunResult {
    let target = api
        .send_message(id, id.as_bytes(), PlanMode::Keep)
        .unwrap()
        .run
        .unwrap();
    let observer = api.clone();
    let result = bounded(move || observer.wait_run(&target))
        .unwrap()
        .result
        .unwrap();
    assert_eq!(result.status, "completed", "{result:?}");
    result
}

fn snapshot(api: &SessionApi) -> Value {
    serde_json::to_value(api.get_snapshot().unwrap()).unwrap()
}

#[test]
fn structural_and_revision_rejections_leave_no_receipt_or_publication() {
    let (_root, api) = scripted(json!([text("unused")]), false);
    let initial = snapshot(&api);
    for (id, operation) in [
        ("".to_owned(), SessionChange::SetPlan { enabled: true }),
        (" ".to_owned(), SessionChange::SetPlan { enabled: true }),
        ("x".repeat(129), SessionChange::SetPlan { enabled: true }),
        (
            "empty-effort".into(),
            SessionChange::SetEffort {
                effort: ReasoningEffort::Named(" ".into()),
            },
        ),
        (
            "long-effort".into(),
            SessionChange::SetEffort {
                effort: ReasoningEffort::Named("x".repeat(129)),
            },
        ),
    ] {
        assert_eq!(
            api.change_session(&id, 0, operation).unwrap_err().code,
            "invalid_argument"
        );
        assert_eq!(api.get_command(&id).unwrap_err().code, "not_found");
        assert_eq!(snapshot(&api), initial);
    }
    assert_eq!(
        api.change_session("stale", 1, SessionChange::SetPlan { enabled: true })
            .unwrap_err()
            .code,
        "conflict"
    );
    assert_eq!(api.wait_command("stale").unwrap_err().code, "not_found");
    assert_eq!(snapshot(&api), initial);
    applied(
        &api,
        &"x".repeat(128),
        SessionChange::SetPlan { enabled: true },
    );
    assert!(api.get_snapshot().unwrap().plan);
    api.close().unwrap();
}

#[test]
fn plan_controls_change_next_run_enforcement_but_never_expand_launch_authority() {
    for read_only in [false, true] {
        let (root, api) = scripted(
            json!([
                write("planned"),
                text("planned"),
                write("implementation"),
                text("done")
            ]),
            read_only,
        );
        let initial_usage = api.get_snapshot().unwrap().usage;
        applied(&api, "plan", SessionChange::SetPlan { enabled: true });
        assert_eq!(api.get_snapshot().unwrap().usage, initial_usage);
        assert_eq!(run(&api, "explore").tool_calls, 1);
        assert!(!root.path().join("planned").exists());
        applied(&api, "implement", SessionChange::SetPlan { enabled: false });
        assert_eq!(api.get_snapshot().unwrap().read_only, read_only);
        run(&api, "implementation");
        assert_eq!(root.path().join("implementation").exists(), !read_only);
        api.close().unwrap();
    }
}

#[test]
fn owner_rejections_are_retained_without_changing_scripted_settings_or_usage() {
    let (_root, api) = scripted(json!([text("still first")]), false);
    for (index, operation) in [
        SessionChange::SetEffort {
            effort: ReasoningEffort::ProviderDefault,
        },
        SessionChange::SetEffort {
            effort: ReasoningEffort::Named("high".into()),
        },
    ]
    .into_iter()
    .enumerate()
    {
        let before = api.get_snapshot().unwrap();
        let id = index.to_string();
        let receipt = change(&api, &id, operation.clone());
        assert_eq!(receipt.state, CommandState::NotApplied);
        assert!(receipt.reason.as_ref().is_some_and(|s| !s.is_empty()));
        let after = api.get_snapshot().unwrap();
        assert!(after.revision > before.revision);
        assert_eq!(after.plan, before.plan);
        assert_eq!(after.reasoning_effort, before.reasoning_effort);
        assert_eq!(after.usage, before.usage);
        assert_eq!(
            api.change_session(&id, before.revision, operation)
                .unwrap()
                .state,
            CommandState::NotApplied
        );
    }
    assert_eq!(run(&api, "next").reply, b"still first");
    api.close().unwrap();
}

#[test]
fn controls_share_request_identity_and_retries_precede_lifecycle_checks() {
    let (_root, api) = scripted(json!([text("unused")]), false);
    let revision = api.get_snapshot().unwrap().revision;
    let operation = SessionChange::SetPlan { enabled: true };
    let receipt = change_at(&api, "control", revision, operation.clone());
    assert_eq!(receipt.state, CommandState::Applied);
    let before = snapshot(&api);
    for (expected_revision, payload) in [
        (revision + 1, operation.clone()),
        (revision, SessionChange::SetPlan { enabled: false }),
        (
            revision,
            SessionChange::SetEffort {
                effort: ReasoningEffort::ProviderDefault,
            },
        ),
    ] {
        assert_eq!(
            api.change_session("control", expected_revision, payload)
                .unwrap_err()
                .code,
            "conflict"
        );
    }
    assert_eq!(
        api.send_message("control", b"message", PlanMode::Keep)
            .unwrap_err()
            .code,
        "conflict"
    );
    assert_eq!(snapshot(&api), before);
    run(&api, "consume fixture response");
    let run = api
        .send_message("message", b"fails offline", PlanMode::Keep)
        .unwrap()
        .run
        .unwrap();
    assert_eq!(
        api.wait_run(&run).unwrap().result.unwrap().status,
        "protocol_error"
    );
    assert_eq!(
        api.get_snapshot().unwrap().lifecycle,
        SessionLifecycle::Blocked
    );
    let blocked = snapshot(&api);
    assert_eq!(
        api.change_session("message", revision, operation.clone())
            .unwrap_err()
            .code,
        "conflict"
    );
    assert_eq!(
        api.change_session("blocked", revision, operation.clone())
            .unwrap_err()
            .code,
        "blocked"
    );
    assert_eq!(snapshot(&api), blocked);
    assert_eq!(api.get_command("blocked").unwrap_err().code, "not_found");
    assert_eq!(
        api.change_session("control", revision, operation.clone())
            .unwrap()
            .state,
        CommandState::Applied
    );
    api.close().unwrap();
    assert_eq!(
        api.change_session("new", revision, operation.clone())
            .unwrap_err()
            .code,
        "unavailable"
    );
    assert_eq!(
        api.change_session("control", revision, operation)
            .unwrap()
            .state,
        CommandState::Applied
    );
    assert_eq!(
        api.wait_command("message").unwrap().state,
        CommandState::Applied
    );
}

#[test]
fn busy_controls_never_queue_behind_active_or_pending_runs() {
    let gate = json!({"blocks":[{"kind":"tool_call","call":{"call_id":"gate","name":"exec",
        "arguments":json!({"argv":["/bin/sh","-c",": > started; while [ ! -f release ]; do /bin/sleep 0.01; done"],"cwd":".","timeout_ms":60000}).to_string()}}]});
    let (root, api) = scripted(json!([gate, text("done"), text("queued")]), false);
    let revision = api.get_snapshot().unwrap().revision;
    applied(&api, "before", SessionChange::SetPlan { enabled: false });
    let active = api
        .send_message("active", b"work", PlanMode::Keep)
        .unwrap()
        .run
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !root.path().join("started").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(root.path().join("started").exists());
    let queued = api
        .send_message("queued", b"later", PlanMode::On)
        .unwrap()
        .run
        .unwrap();
    let before = snapshot(&api);
    for (index, operation) in [
        SessionChange::SetPlan { enabled: true },
        SessionChange::SetEffort {
            effort: ReasoningEffort::Named("high".into()),
        },
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("busy-{index}");
        let writer = api.clone();
        let request_id = id.clone();
        assert_eq!(
            bounded(move || writer.change_session(&request_id, revision, operation))
                .unwrap_err()
                .code,
            "busy"
        );
        assert_eq!(api.get_command(&id).unwrap_err().code, "not_found");
        assert_eq!(snapshot(&api), before);
    }
    assert_eq!(
        api.change_session(
            "before",
            revision,
            SessionChange::SetPlan { enabled: false }
        )
        .unwrap()
        .state,
        CommandState::Applied
    );
    assert_eq!(
        api.wait_command("active").unwrap().state,
        CommandState::Applied
    );
    api.cancel_run(&queued).unwrap();
    std::fs::write(root.path().join("release"), b"").unwrap();
    let reader = api.clone();
    assert_eq!(
        bounded(move || reader.wait_run(&active))
            .unwrap()
            .result
            .unwrap()
            .status,
        "completed"
    );
    assert!(!api.get_snapshot().unwrap().plan);
    api.close().unwrap();
}

#[test]
fn concurrent_controls_have_one_revision_winner_and_identical_requests_deduplicate() {
    for identical in [false, true] {
        let (_root, api) = scripted(json!([text("unused")]), false);
        let revision = api.get_snapshot().unwrap().revision;
        let barrier = Arc::new(Barrier::new(9));
        let (tx, rx) = mpsc::channel();
        for index in 0..8 {
            let api = api.clone();
            let barrier = barrier.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                let id = if identical {
                    "same".into()
                } else {
                    index.to_string()
                };
                barrier.wait();
                let result =
                    api.change_session(&id, revision, SessionChange::SetPlan { enabled: true });
                tx.send((id, result)).unwrap();
            });
        }
        barrier.wait();
        let mut admitted = Vec::new();
        for _ in 0..8 {
            let (id, result) = rx.recv_timeout(Duration::from_secs(30)).unwrap();
            match result {
                Ok(receipt) => {
                    assert!(receipt.run.is_none());
                    admitted.push(id);
                }
                Err(error) => {
                    assert!(!identical);
                    assert!(matches!(error.code, "busy" | "conflict"));
                    assert_eq!(api.get_command(&id).unwrap_err().code, "not_found");
                }
            }
        }
        assert_eq!(admitted.len(), if identical { 8 } else { 1 });
        let reader = api.clone();
        let id = admitted[0].clone();
        assert_eq!(
            bounded(move || reader.wait_command(&id)).unwrap().state,
            CommandState::Applied
        );
        assert!(api.get_snapshot().unwrap().plan);
        assert!(api.get_snapshot().unwrap().live_runs.is_empty());
        api.close().unwrap();
    }
}

#[test]
fn controls_share_receipt_capacity_without_consuming_live_run_capacity() {
    let (_root, api) = scripted(json!([text("last")]), false);
    let mut first_revision = 0;
    for index in 0..255 {
        let revision = api.get_snapshot().unwrap().revision;
        if index == 0 {
            first_revision = revision;
        }
        let receipt = change_at(
            &api,
            &index.to_string(),
            revision,
            SessionChange::SetPlan { enabled: false },
        );
        assert_eq!(receipt.state, CommandState::Applied);
        assert!(api.get_snapshot().unwrap().live_runs.is_empty());
    }
    let target = api
        .send_message("last", b"last", PlanMode::Keep)
        .unwrap()
        .run
        .unwrap();
    let reader = api.clone();
    let run_ref = target.clone();
    bounded(move || reader.wait_run(&run_ref)).unwrap();
    let before = snapshot(&api);
    let revision = api.get_snapshot().unwrap().revision;
    assert_eq!(
        api.change_session(
            "overflow",
            revision,
            SessionChange::SetPlan { enabled: false }
        )
        .unwrap_err()
        .code,
        "resource_exhausted"
    );
    assert_eq!(
        api.send_message("overflow-message", b"no", PlanMode::Keep)
            .unwrap_err()
            .code,
        "resource_exhausted"
    );
    assert_eq!(api.get_command("overflow").unwrap_err().code, "not_found");
    assert_eq!(snapshot(&api), before);
    assert_eq!(
        api.change_session(
            "0",
            first_revision,
            SessionChange::SetPlan { enabled: false }
        )
        .unwrap()
        .state,
        CommandState::Applied
    );
    assert!(api.cancel_run(&target).unwrap().result.is_some());
    let closer = api.clone();
    assert_eq!(
        bounded(move || closer.close()).unwrap().lifecycle,
        SessionLifecycle::Closed
    );
}

const CHILD_ROOT: &str = "REAGENT_CONTROLS_TEST_ROOT";

fn isolated(name: &str, responses: Vec<Value>) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        return Some(root.into());
    }
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let directory = root.path().to_path_buf();
    let expected = responses.len();
    let server = std::thread::spawn(move || {
        let mut count = 0;
        while !stopped.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let request = read_request(&mut stream);
                    std::fs::write(
                        directory.join(format!("request-{count}.json")),
                        request.to_string(),
                    )
                    .unwrap();
                    let response = responses
                        .get(count)
                        .cloned()
                        .unwrap_or_else(|| json!({"error":"unexpected inference"}));
                    count += 1;
                    let body = response.to_string();
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2))
                }
                Err(error) => panic!("local provider accept failed: {error}"),
            }
        }
        count
    });
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", name, "--nocapture"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root.path())
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("OPENAI_API_KEY", "offline-fixture")
        .env("ANTHROPIC_API_KEY", "offline-fixture")
        .env("REAGENT_OPENAI_BASE_URL", &endpoint)
        .env("REAGENT_ANTHROPIC_BASE_URL", &endpoint)
        .env("REAGENT_RESPONSE_HEADER_TIMEOUT", "3")
        .env("REAGENT_RESPONSE_IDLE_TIMEOUT", "3")
        .env(CHILD_ROOT, root.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(90);
    let timed_out = loop {
        if child.try_wait().unwrap().is_some() {
            break false;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            break true;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let output = child.wait_with_output().unwrap();
    stop.store(true, Ordering::Release);
    let requests = server.join().unwrap();
    assert!(
        !timed_out && output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(requests, expected, "settings must not start inference");
    None
}

fn read_request(stream: &mut TcpStream) -> Value {
    // macOS can inherit the listener's nonblocking flag on accepted sockets.
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut headers = Vec::new();
    while !headers.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        headers.push(byte[0]);
        assert!(headers.len() < 64 << 10);
    }
    let headers = String::from_utf8(headers).unwrap();
    let size: usize = headers
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().unwrap())
        })
        .unwrap();
    let mut body = vec![0; size];
    stream.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn provider_reply(output: Value) -> Value {
    json!({"id":"local-response","status":"completed","model":"gpt-6.1-sol","output":output,
        "usage":{"input_tokens":11,"input_tokens_details":{"cached_tokens":0},"output_tokens":3}})
}

fn provider_text() -> Value {
    provider_reply(
        json!([{"type":"message","id":"local-message","role":"assistant",
        "content":[{"type":"output_text","text":"done"}]}]),
    )
}

fn live(root: &Path, model: &str, effort: Option<&str>) -> SessionApi {
    open_session(SessionOptions {
        workspace: root.into(),
        model: Some(model.into()),
        reasoning_effort: effort.map(str::to_owned),
        agents: false,
        ..Default::default()
    })
    .unwrap()
}

fn checkpoint(api: &SessionApi) -> (PathBuf, Value) {
    let path = reagent::checkpoint::directory(&api.get_snapshot().unwrap().session.session_id)
        .unwrap()
        .join("checkpoint.json");
    let saved = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    (path, saved)
}

fn request(root: &Path, index: usize) -> Value {
    serde_json::from_slice(&std::fs::read(root.join(format!("request-{index}.json"))).unwrap())
        .unwrap()
}

#[test]
fn live_controls_affect_next_request_preserve_accounting_and_resume_without_replay() {
    let tool = provider_reply(
        json!([{"type":"function_call","id":"local-call","call_id":"write","name":"write_file",
        "arguments":json!({"path":"forbidden","content":"bad"}).to_string()}]),
    );
    let Some(root) = isolated(
        "live_controls_affect_next_request_preserve_accounting_and_resume_without_replay",
        vec![tool, provider_text(), provider_text()],
    ) else {
        return;
    };
    let api = live(&root, "gpt-6.1-sol", Some("high"));
    let initial_usage = api.get_snapshot().unwrap().usage;
    applied(
        &api,
        "medium",
        SessionChange::SetEffort {
            effort: ReasoningEffort::Named("medium".into()),
        },
    );
    applied(&api, "plan", SessionChange::SetPlan { enabled: true });
    assert_eq!(api.get_snapshot().unwrap().usage, initial_usage);
    let (_, saved) = checkpoint(&api);
    assert!(saved["state"]["history"]
        .as_array()
        .is_none_or(Vec::is_empty));
    assert!(!root.join("request-0.json").exists());
    let result = run(&api, "explore without writing");
    assert_eq!(result.steps, 2);
    assert!(!root.join("forbidden").exists());
    let first = request(&root, 0);
    assert_eq!(first["reasoning"]["effort"], "medium");
    assert!(first["input"]
        .to_string()
        .contains("re:agent plan mode is on"));
    assert!(request(&root, 1)["input"].to_string().contains("plan_mode"));
    let usage = api.get_snapshot().unwrap().usage;
    assert_eq!(usage, result.usage);
    let (_, before) = checkpoint(&api);
    applied(&api, "off-plan", SessionChange::SetPlan { enabled: false });
    let (_, after) = checkpoint(&api);
    assert_eq!(after["state"]["history"], before["state"]["history"]);
    assert_eq!(after["state"]["prompt"], before["state"]["prompt"]);
    assert_eq!(api.get_snapshot().unwrap().reasoning_effort, "medium");
    for (index, effort) in ["1", "MEDIUM", "none", " medium"].into_iter().enumerate() {
        let receipt = change(
            &api,
            &format!("invalid-{index}"),
            SessionChange::SetEffort {
                effort: ReasoningEffort::Named(effort.into()),
            },
        );
        assert_eq!(receipt.state, CommandState::NotApplied);
        let rejected = api.get_snapshot().unwrap();
        assert_eq!(rejected.reasoning_effort, "medium");
        assert_eq!(rejected.usage, usage);
    }
    applied(
        &api,
        "same-effort",
        SessionChange::SetEffort {
            effort: ReasoningEffort::Named("medium".into()),
        },
    );
    let unchanged = api.get_snapshot().unwrap();
    assert_eq!(unchanged.reasoning_effort, "medium");
    assert_eq!(unchanged.usage, usage);
    applied(
        &api,
        "default",
        SessionChange::SetEffort {
            effort: ReasoningEffort::ProviderDefault,
        },
    );
    let defaulted = api.get_snapshot().unwrap();
    assert!(defaulted.reasoning_effort.is_empty());
    assert_eq!(defaulted.usage, usage);
    assert!(!root.join("request-2.json").exists());
    let second = run(&api, "continue with provider default");
    let next = request(&root, 2);
    assert!(next.get("reasoning").is_none());
    assert_eq!(next["input"][0], first["input"][0]);
    assert_eq!(first["input"][0]["role"], "developer");
    assert!(next["input"]
        .to_string()
        .contains("plan mode ended before this message"));
    assert_eq!(
        api.get_snapshot().unwrap().usage.input_tokens,
        usage.input_tokens + second.usage.input_tokens
    );
    applied(
        &api,
        "low",
        SessionChange::SetEffort {
            effort: ReasoningEffort::Named("low".into()),
        },
    );
    let before = api.get_snapshot().unwrap();
    assert_eq!(before.reasoning_effort, "low");
    let (_, saved) = checkpoint(&api);
    api.close().unwrap();
    let resumed = resume_session(&before.session.session_id).unwrap();
    let after = resumed.get_snapshot().unwrap();
    assert_eq!(after.reasoning_effort, "low");
    assert!(!after.plan);
    assert_eq!(after.usage, before.usage);
    assert!(after.live_runs.is_empty());
    assert!(after.pending_request_ids.is_empty());
    assert_eq!(resumed.get_command("low").unwrap_err().code, "not_found");
    assert_eq!(
        checkpoint(&resumed).1["state"]["history"],
        saved["state"]["history"]
    );
    resumed.close().unwrap();
}

#[test]
fn effort_validates_the_current_model_without_silently_defaulting() {
    let Some(root) = isolated(
        "effort_validates_the_current_model_without_silently_defaulting",
        vec![],
    ) else {
        return;
    };
    for (model, initial_effort, supported) in [
        ("unlisted-model", Some("high"), false),
        ("gpt-6.1-terra", None, true),
        ("claude-haiku-5-5", None, true),
        ("gpt-6.1-sol", Some("unsupported"), true),
    ] {
        let api = live(&root, model, initial_effort);
        let before = api.get_snapshot().unwrap();
        for (id, effort, expected) in [
            ("named", ReasoningEffort::Named("high".into()), "high"),
            ("default", ReasoningEffort::ProviderDefault, ""),
        ] {
            let receipt = change(&api, id, SessionChange::SetEffort { effort });
            assert_eq!(
                receipt.state,
                if supported {
                    CommandState::Applied
                } else {
                    CommandState::NotApplied
                },
                "{model}: {receipt:?}"
            );
            let expected = if supported {
                expected
            } else {
                before.reasoning_effort.as_str()
            };
            assert_eq!(
                api.get_snapshot().unwrap().reasoning_effort,
                expected,
                "{model}: {id}"
            );
        }
        api.close().unwrap();
    }
}

#[test]
fn failed_control_persistence_rolls_back_blocks_mutation_and_still_allows_close() {
    let Some(root) = isolated(
        "failed_control_persistence_rolls_back_blocks_mutation_and_still_allows_close",
        vec![],
    ) else {
        return;
    };
    for no_op in [false, true] {
        let api = live(&root, "gpt-6.1-sol", Some("high"));
        applied(&api, "plan", SessionChange::SetPlan { enabled: true });
        let before = api.get_snapshot().unwrap();
        let (path, _) = checkpoint(&api);
        let backup = path.with_extension("saved");
        std::fs::rename(&path, &backup).unwrap();
        std::fs::create_dir(&path).unwrap();
        let operation = SessionChange::SetPlan { enabled: no_op };
        let receipt = change_at(&api, "failed", before.revision, operation.clone());
        assert_eq!(receipt.state, CommandState::NotApplied);
        assert!(receipt.reason.is_some());
        let after = api.get_snapshot().unwrap();
        assert!(after.plan);
        assert_eq!(after.reasoning_effort, before.reasoning_effort);
        assert_eq!(after.usage, before.usage);
        assert!(after.persistence_error.is_some());
        assert_eq!(after.lifecycle, SessionLifecycle::Blocked);
        assert!(after.live_runs.is_empty());
        assert!(after.pending_request_ids.is_empty());
        assert_eq!(
            api.change_session("blocked", 0, SessionChange::SetPlan { enabled: false })
                .unwrap_err()
                .code,
            "blocked"
        );
        assert_eq!(
            api.send_message("blocked-message", b"no", PlanMode::Keep)
                .unwrap_err()
                .code,
            "blocked"
        );
        assert_eq!(api.get_command("blocked").unwrap_err().code, "not_found");
        assert_eq!(
            api.change_session("failed", before.revision, operation)
                .unwrap()
                .state,
            CommandState::NotApplied
        );
        let closer = api.clone();
        assert_eq!(
            bounded(move || closer.close()).unwrap().lifecycle,
            SessionLifecycle::Closed
        );
        std::fs::remove_dir(&path).unwrap();
        std::fs::rename(&backup, &path).unwrap();
        let resumed = resume_session(&before.session.session_id).unwrap();
        assert!(resumed.get_snapshot().unwrap().plan);
        assert!(resumed.get_snapshot().unwrap().persistence_error.is_none());
        assert_eq!(resumed.get_command("failed").unwrap_err().code, "not_found");
        resumed.close().unwrap();
    }
}

#[test]
fn local_http_fixture_reads_a_nonblocking_stream_before_the_client_sends() {
    use std::os::fd::AsRawFd;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    client
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let (mut server, _) = listener.accept().unwrap();
    server.set_nonblocking(true).unwrap();
    let fd = server.as_raw_fd();
    let request = json!({"message":"split request"});
    let body = request.to_string();
    std::thread::scope(|scope| {
        let reader = scope.spawn(|| read_request(&mut server));
        let deadline = Instant::now() + Duration::from_secs(30);
        // Hold back the bytes until the fixture resets inherited socket flags.
        loop {
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            assert!(flags >= 0);
            if flags & libc::O_NONBLOCK == 0 || reader.is_finished() || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        write!(
            client,
            "POST /v1/responses HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        client.write_all(body.as_bytes()).unwrap();
        assert_eq!(
            reader.join().expect("fixture must wait for request bytes"),
            request
        );
    });
}

#[test]
fn fast_controls_affect_next_request_and_resume_without_changing_model_or_effort() {
    let Some(root) = isolated(
        "fast_controls_affect_next_request_and_resume_without_changing_model_or_effort",
        vec![provider_text(); 4],
    ) else {
        return;
    };
    let api = live(&root, "gpt-6.1-sol", Some("high"));
    let initial = api.get_snapshot().unwrap();
    assert!(!initial.fast);
    run(&api, "standard");
    assert!(request(&root, 0).get("service_tier").is_none());
    let before = api.get_snapshot().unwrap();
    applied(&api, "fast", SessionChange::SetFast { enabled: true });
    let after = api.get_snapshot().unwrap();
    assert!(after.fast);
    assert_eq!(after.session, before.session);
    assert_eq!(after.model, before.model);
    assert_eq!(after.reasoning_effort, before.reasoning_effort);
    assert_eq!(after.usage, before.usage);
    run(&api, "priority");
    assert_eq!(request(&root, 1)["service_tier"], "priority");
    assert_eq!(request(&root, 1)["reasoning"]["effort"], "high");
    assert_eq!(checkpoint(&api).1["state"]["fast"], true);
    api.close().unwrap();
    let api = resume_session(&initial.session.session_id).unwrap();
    assert!(api.get_snapshot().unwrap().fast);
    run(&api, "resumed-priority");
    assert_eq!(request(&root, 2)["service_tier"], "priority");
    applied(&api, "standard", SessionChange::SetFast { enabled: false });
    assert!(!api.get_snapshot().unwrap().fast);
    assert!(checkpoint(&api).1["state"].get("fast").is_none());
    run(&api, "standard-again");
    assert!(request(&root, 3).get("service_tier").is_none());
    api.close().unwrap();
    let api = resume_session(&initial.session.session_id).unwrap();
    assert!(!api.get_snapshot().unwrap().fast);
    api.close().unwrap();
}

#[test]
fn fast_controls_reject_unknown_support_and_model_switches_disable_unsupported_fast() {
    let Some(root) = isolated(
        "fast_controls_reject_unknown_support_and_model_switches_disable_unsupported_fast",
        vec![],
    ) else {
        return;
    };
    for model in [
        "claude-haiku-5-5",
        "claude-sonnet-5-5",
        "gpt-6-luna",
        "gpt-future",
    ] {
        let api = live(&root, model, None);
        let before = api.get_snapshot().unwrap();
        let receipt = change(
            &api,
            "unsupported",
            SessionChange::SetFast { enabled: true },
        );
        assert_eq!(receipt.state, CommandState::NotApplied);
        assert!(receipt.reason.unwrap().contains("not supported"));
        let after = api.get_snapshot().unwrap();
        assert!(!after.fast);
        assert_eq!(after.model, before.model);
        assert_eq!(after.reasoning_effort, before.reasoning_effort);
        assert_eq!(after.usage, before.usage);
        applied(&api, "off", SessionChange::SetFast { enabled: false });
        api.close().unwrap();
    }
    let api = live(&root, "gpt-6.1-sol", None);
    applied(&api, "fast", SessionChange::SetFast { enabled: true });
    for (model, fast) in [
        ("claude-opus-5-5", true),
        ("claude-fable-5-2", true),
        ("gpt-6.3-astra", true),
        ("claude-haiku-5-5", false),
        ("gpt-6.1-sol", false),
    ] {
        applied(
            &api,
            model,
            SessionChange::SwitchModel {
                model: model.into(),
                history: reagent::session_api::HistoryMode::Carry,
            },
        );
        assert_eq!(api.get_snapshot().unwrap().fast, fast);
    }
    api.close().unwrap();
}
