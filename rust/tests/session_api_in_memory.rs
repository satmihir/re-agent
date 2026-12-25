use reagent::session_api::{
    open_session, resume_session, PlanMode, RunInfo, RunRef, SessionApi, SessionOptions,
};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const ROOT: &str = "REAGENT_IN_MEMORY_TEST_ROOT";
const DEADLINE: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(5);
const UNAVAILABLE: &str =
    r#"{"error":{"message":"fixture temporarily unavailable","code":"server_error"}}"#;

#[derive(Clone, Copy)]
enum Reply {
    Text(&'static str),
    HeldText(&'static str, &'static str),
    Unavailable,
}

fn frame(event: Value) -> String {
    format!(
        "event: {}\ndata: {event}\n\n",
        event["type"].as_str().unwrap()
    )
}

fn delta(text: &str) -> String {
    frame(
        json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":text}),
    )
}

fn completed(text: &str) -> String {
    frame(json!({"type":"response.completed","response":{
        "id":"fixture","status":"completed","model":"gpt-6.1-sol",
        "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}],
        "usage":{"input_tokens":11,"output_tokens":3}
    }}))
}

fn read_request(stream: &mut TcpStream) -> Vec<u8> {
    let mut reader = BufReader::new(stream);
    let mut header = String::new();
    reader.read_line(&mut header).unwrap();
    assert_eq!(header.split_whitespace().nth(1), Some("/v1/responses"));
    let mut length = None;
    loop {
        header.clear();
        assert_ne!(reader.read_line(&mut header).unwrap(), 0);
        if header == "\r\n" {
            break;
        }
        if let Some((key, value)) = header.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse().unwrap());
            }
        }
    }
    let mut body = vec![0; length.unwrap()];
    reader.read_exact(&mut body).unwrap();
    body
}

fn request_path(root: &Path, index: usize) -> PathBuf {
    root.join(format!("request-{index}.json"))
}

fn release_path(root: &Path, index: usize) -> PathBuf {
    root.join(format!("release-{index}"))
}

fn serve(listener: TcpListener, root: &Path, replies: &[Reply], stop: &AtomicBool) -> usize {
    let mut index = 0;
    while !stop.load(Ordering::Acquire) {
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(POLL);
                continue;
            }
            Err(e) => panic!("accept provider request: {e}"),
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(DEADLINE)).unwrap();
        stream.set_write_timeout(Some(DEADLINE)).unwrap();
        let reply = replies.get(index).expect("unexpected provider request");
        let body = read_request(&mut stream);
        let path = request_path(root, index);
        let staged = path.with_extension("tmp");
        fs::write(&staged, body).unwrap();
        fs::rename(&staged, path).unwrap();

        let wait_for_release = || {
            let release = release_path(root, index);
            while !release.exists() && !stop.load(Ordering::Acquire) {
                thread::sleep(POLL);
            }
            !stop.load(Ordering::Acquire)
        };
        if !matches!(reply, Reply::Unavailable) {
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").unwrap();
        }
        match *reply {
            Reply::Text(text) => write!(stream, "{}{}", delta(text), completed(text)).unwrap(),
            Reply::HeldText(prefix, text) => {
                stream.write_all(delta(prefix).as_bytes()).unwrap();
                if !wait_for_release() {
                    return index;
                }
                let rest = text.strip_prefix(prefix).unwrap();
                write!(stream, "{}{}", delta(rest), completed(text)).unwrap();
            }
            Reply::Unavailable => {
                if !wait_for_release() {
                    return index;
                }
                write!(stream, "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{UNAVAILABLE}", UNAVAILABLE.len()).unwrap();
            }
        }
        index += 1;
    }
    index
}

fn isolated(name: &str, replies: &[Reply]) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os(ROOT) {
        return Some(root.into());
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let stop = AtomicBool::new(false);
    let (output, requests) = thread::scope(|scope| {
        let server = scope.spawn(|| serve(listener, &root, replies, &stop));
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .current_dir(&root)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &root)
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("OPENAI_API_KEY", "zq-in-memory-fixture")
            .env("REAGENT_OPENAI_BASE_URL", endpoint)
            .env("REAGENT_RESPONSE_HEADER_TIMEOUT", "60")
            .env("REAGENT_RESPONSE_IDLE_TIMEOUT", "60")
            .env(ROOT, &root)
            .output();
        stop.store(true, Ordering::Release);
        (output.unwrap(), server.join().unwrap())
    });
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(requests, replies.len());
    None
}

fn await_request(root: &Path, index: usize) -> String {
    let path = request_path(root, index);
    let end = Instant::now() + DEADLINE;
    while !path.exists() {
        assert!(Instant::now() < end, "missing {}", path.display());
        thread::sleep(POLL);
    }
    fs::read_to_string(path).unwrap()
}

fn cache(root: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        root.join("Library/Caches")
    } else {
        root.join("cache")
    }
}

fn assert_absent(path: &Path) {
    assert!(!path.try_exists().unwrap(), "unexpected {}", path.display());
}

fn chat_options(root: &Path) -> SessionOptions {
    SessionOptions {
        workspace: root.into(),
        model: Some("gpt-6.1-sol".into()),
        reasoning_effort: Some("low".into()),
        tool_free: true,
        ..Default::default()
    }
}

fn send(api: &SessionApi, id: &str, text: &str) -> RunRef {
    api.send_message(id, text.as_bytes(), PlanMode::Keep)
        .unwrap()
        .run
        .unwrap()
}

fn expect_reply(api: &SessionApi, run: &RunRef, text: &str) -> RunInfo {
    let info = api.wait_run(run).unwrap();
    let result = info.result.as_ref().unwrap();
    assert_eq!(result.status, "completed", "{result:?}");
    assert_eq!(result.reply, text.as_bytes());
    info
}

fn assert_history(request: &str, expected: &[(&str, &str)]) {
    let body: Value = serde_json::from_str(request).unwrap();
    let turns: Vec<_> = body["input"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| {
            let role = item["role"].as_str()?;
            matches!(role, "user" | "assistant")
                .then(|| (role, item["content"][0]["text"].as_str().unwrap()))
        })
        .collect();
    assert_eq!(turns, expected);
}

#[test]
fn in_memory_session_streams_and_retains_turns_without_a_cache_or_resume() {
    let Some(root) = isolated(
        "in_memory_session_streams_and_retains_turns_without_a_cache_or_resume",
        &[
            Reply::HeldText("First", "First reply"),
            Reply::Text("Second reply"),
        ],
    ) else {
        return;
    };
    let cache = cache(&root);
    assert_absent(&cache);
    let api = open_session(SessionOptions {
        in_memory: true,
        ..chat_options(&root)
    })
    .unwrap();
    let id = api.get_snapshot().unwrap().session.session_id;
    assert_absent(&cache);

    let first = send(&api, "one", "First question");
    let end = Instant::now() + DEADLINE;
    let mut cursor = None;
    let mut preview = String::new();
    while preview != "First" {
        assert!(Instant::now() < end, "preview stalled at {preview:?}");
        let page = api.read_preview(&first, cursor, 100, None).unwrap();
        assert!(!page.finished, "Run finished before its preview arrived");
        preview.push_str(&page.text);
        cursor = Some(page.next);
    }
    assert!(api.get_run(&first).unwrap().trace_path.is_none());
    assert_absent(&cache);
    fs::write(release_path(&root, 0), []).unwrap();
    assert!(expect_reply(&api, &first, "First reply")
        .trace_path
        .is_none());
    assert_absent(&cache);

    let second = send(&api, "two", "Second question");
    assert!(expect_reply(&api, &second, "Second reply")
        .trace_path
        .is_none());
    assert_history(
        &await_request(&root, 1),
        &[
            ("user", "First question"),
            ("assistant", "First reply"),
            ("user", "Second question"),
        ],
    );
    assert_absent(&cache);
    api.close().unwrap();
    assert_absent(&cache);
    let Err(error) = resume_session(&id) else {
        panic!("in-memory Session {id} resumed after close");
    };
    assert_eq!(error.code, "unavailable", "{error:?}");
    assert_absent(&cache);
}

#[test]
fn in_memory_session_does_not_write_cache_on_provider_failure_or_retry() {
    let Some(root) = isolated(
        "in_memory_session_does_not_write_cache_on_provider_failure_or_retry",
        &[Reply::Unavailable, Reply::Unavailable],
    ) else {
        return;
    };
    let cache = cache(&root);
    let api = open_session(SessionOptions {
        in_memory: true,
        ..chat_options(&root)
    })
    .unwrap();
    let run = send(&api, "retry", "Retry this question");
    let first = await_request(&root, 0);
    assert_absent(&cache);
    fs::write(release_path(&root, 0), []).unwrap();
    assert_eq!(await_request(&root, 1), first);
    assert_absent(&cache);
    fs::write(release_path(&root, 1), []).unwrap();
    let info = api.wait_run(&run).unwrap();
    assert!(info.trace_path.is_none());
    let result = info.result.unwrap();
    assert_eq!(result.status, "provider_error", "{result:?}");
    assert!(
        result.reason.contains("fixture temporarily unavailable"),
        "{result:?}"
    );
    assert_absent(&cache);
    api.close().unwrap();
    assert_absent(&cache);
}

fn assert_http_trace(info: &RunInfo, path: &Path, request: &str, reply: &str) {
    assert_eq!(info.trace_path.as_deref(), Some(path));
    let trace = fs::read_to_string(path).unwrap();
    let attempts: Vec<_> = trace
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|event| event["type"].as_str().unwrap().starts_with("api.attempt."))
        .collect();
    assert_eq!(attempts.len(), 2, "{trace}");
    assert_eq!(attempts[0]["type"], "api.attempt.started");
    assert_eq!(attempts[0]["data"]["request_body"], request);
    assert_eq!(attempts[1]["type"], "api.attempt.finished");
    assert_eq!(attempts[1]["data"]["http_status"], 200);
    assert_eq!(
        attempts[1]["data"]["response_body"],
        format!("{}{}", delta(reply), completed(reply))
    );
}

#[test]
fn default_session_persists_and_resumes_alongside_an_in_memory_session() {
    let Some(root) = isolated(
        "default_session_persists_and_resumes_alongside_an_in_memory_session",
        &[
            Reply::Text("Saved reply"),
            Reply::Text("Private reply"),
            Reply::Text("Resumed reply"),
        ],
    ) else {
        return;
    };
    let cache = cache(&root).join("reagent");
    let private = open_session(SessionOptions {
        in_memory: true,
        ..chat_options(&root)
    })
    .unwrap();
    let private_id = private.get_snapshot().unwrap().session.session_id;
    let persistent = open_session(chat_options(&root)).unwrap();
    let id = persistent.get_snapshot().unwrap().session.session_id;

    let saved = send(&persistent, "saved", "Save this question");
    let info = expect_reply(&persistent, &saved, "Saved reply");
    let checkpoint = cache.join("sessions").join(&id).join("checkpoint.json");
    let before = fs::read(&checkpoint).unwrap();
    assert_http_trace(
        &info,
        &cache.join("runs").join(&saved.run_id).join("events.jsonl"),
        &await_request(&root, 0),
        "Saved reply",
    );

    let hidden = send(&private, "private", "Keep this question in memory");
    assert!(expect_reply(&private, &hidden, "Private reply")
        .trace_path
        .is_none());
    private.close().unwrap();
    assert_absent(&cache.join("sessions").join(private_id));
    assert_absent(&cache.join("runs").join(hidden.run_id));
    assert_eq!(fs::read(checkpoint).unwrap(), before);
    persistent.close().unwrap();

    let resumed = resume_session(&id).unwrap();
    assert_eq!(resumed.get_snapshot().unwrap().session.session_id, id);
    let next = send(&resumed, "next", "Continue the saved conversation");
    expect_reply(&resumed, &next, "Resumed reply");
    assert_history(
        &await_request(&root, 2),
        &[
            ("user", "Save this question"),
            ("assistant", "Saved reply"),
            ("user", "Continue the saved conversation"),
        ],
    );
    resumed.close().unwrap();
}
