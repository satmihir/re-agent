use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn terminal_trace_reports_checkpoint_failure_after_interrupted_request() {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let trace_dir = root.path().join("traces");
    let cache = if cfg!(target_os = "macos") {
        root.path().join("Library/Caches")
    } else {
        root.path().join("cache")
    };
    let mut child = Command::new(env!("CARGO_BIN_EXE_reagent"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root.path())
        .env("XDG_CACHE_HOME", &cache)
        .env("NO_COLOR", "1")
        .env("OPENAI_API_KEY", "offline-key")
        .env(
            "REAGENT_OPENAI_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        )
        .args(["chat", "--workspace"])
        .arg(root.path())
        .args(["--model", "gpt-6-luna", "--trace-dir"])
        .arg(&trace_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"hello\n").unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let (mut stream, _) = loop {
        match listener.accept() {
            Ok(connection) => break connection,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(
                    Instant::now() < deadline && child.try_wait().unwrap().is_none(),
                    "request did not start"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("accept: {error}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut received = Vec::new();
    while !received.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        received.push(byte[0]);
    }
    let sessions = cache.join("reagent/sessions");
    let session = std::fs::read_dir(&sessions)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::rename(&session, sessions.join("saved")).unwrap();
    std::fs::write(&session, b"block checkpoint directory").unwrap();
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGINT) }, 0);
    let deadline = Instant::now() + Duration::from_secs(15);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("interrupted chat did not terminate");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("checkpoint failed"));
    let trace = std::fs::read_dir(trace_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("events.jsonl");
    let events: Vec<Value> = std::fs::read_to_string(trace)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let finished = events
        .iter()
        .find(|event| event["type"] == "run.finished")
        .unwrap();
    assert_eq!(finished["data"]["status"], "persistence_error");
    assert!(finished["data"]["reason"]
        .as_str()
        .unwrap()
        .contains("checkpoint"));
    assert!(finished["data"].get("resumable").is_none());
}

#[test]
fn empty_refusal_is_never_reported_as_success() {
    use serde_json::json;
    for (index, blocks) in [
        json!([{"kind":"refusal","text":""}]),
        json!([{"kind":"refusal","text":" \n\t"}]),
        json!([{"kind":"text","text":"partial text"},{"kind":"refusal","text":""}]),
        json!([{"kind":"refusal","text":"No."}]),
    ]
    .into_iter()
    .enumerate()
    {
        let root = tempfile::tempdir().unwrap();
        let script = root.path().join("script.json");
        let trace = root.path().join("trace.jsonl");
        std::fs::write(&script, json!([{"blocks":blocks}]).to_string()).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_reagent"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", root.path())
            .env("XDG_CACHE_HOME", root.path().join("cache"))
            .args(["run", "--workspace"])
            .arg(root.path())
            .arg("--scripted")
            .arg(&script)
            .arg("--trace-file")
            .arg(&trace)
            .arg("perform the task")
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(1),
            "case {index}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let events: Vec<Value> = std::fs::read_to_string(trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let last = events.last().unwrap();
        assert_eq!(last["type"], "run.finished");
        assert_eq!(last["data"]["status"], "refused", "case {index}");
        assert_eq!(last["data"]["reason"], "the model refused the task");
        assert!(!events.iter().any(|e| e["type"] == "tool.started"));
    }
}
