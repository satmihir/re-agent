use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn effort_changes_do_not_present_pinned_effort_as_current() {
    use reagent::session_api::{
        open_session, resume_session, CommandState, PlanMode, ReasoningEffort, SessionChange,
        SessionOptions,
    };
    use serde_json::json;
    const ROOT: &str = "REAGENT_EFFORT_CONTEXT_TEST_ROOT";
    if let Some(root) = std::env::var_os(ROOT) {
        let api = open_session(SessionOptions {
            workspace: root.into(),
            model: Some("gpt-6-luna".into()),
            reasoning_effort: Some("high".into()),
            agents: false,
            ..Default::default()
        })
        .unwrap();
        let run = |api: &reagent::session_api::SessionApi, id: &str| {
            let target = api
                .send_message(id, id.as_bytes(), PlanMode::Keep)
                .unwrap()
                .run
                .unwrap();
            assert_eq!(
                api.wait_run(&target).unwrap().result.unwrap().status,
                "completed"
            );
        };
        let change = |api: &reagent::session_api::SessionApi, id: &str, effort: ReasoningEffort| {
            let revision = api.get_snapshot().unwrap().revision;
            api.change_session(id, revision, SessionChange::SetEffort { effort })
                .unwrap();
            assert_eq!(api.wait_command(id).unwrap().state, CommandState::Applied);
        };
        run(&api, "first");
        change(&api, "medium", ReasoningEffort::Named("medium".into()));
        run(&api, "second");
        let id = api.get_snapshot().unwrap().session.session_id;
        api.close().unwrap();
        let api = resume_session(&id).unwrap();
        change(&api, "default", ReasoningEffort::ProviderDefault);
        run(&api, "third");
        change(&api, "high", ReasoningEffort::Named("high".into()));
        run(&api, "fourth");
        api.close().unwrap();
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(30);
        while requests.len() < 4 && Instant::now() < deadline {
            let (mut stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(error) => panic!("accept: {error}"),
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut headers = Vec::new();
            while !headers.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                headers.push(byte[0]);
            }
            let headers = String::from_utf8(headers).unwrap();
            let size: usize = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse().unwrap())
                })
                .unwrap();
            let mut body = vec![0; size];
            stream.read_exact(&mut body).unwrap();
            requests.push(serde_json::from_slice::<Value>(&body).unwrap());
            let body = json!({"id":"fixture","status":"completed","model":"gpt-6-luna","output":[{"type":"message","id":"reply","role":"assistant","content":[{"type":"output_text","text":"done"}]}],"usage":{"input_tokens":10,"output_tokens":2}}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        }
        requests
    });
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "effort_changes_do_not_present_pinned_effort_as_current",
            "--nocapture",
        ])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root.path())
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("OPENAI_API_KEY", "offline-fixture")
        .env("REAGENT_OPENAI_BASE_URL", endpoint)
        .env(ROOT, root.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(35);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let output = child.wait_with_output().unwrap();
    let requests = server.join().unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[0]["input"][0]["role"], "developer");
    let instructions = requests[0]["input"][0]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(
        instructions
            .contains("Reasoning effort at prompt pin: high (may change during the Session)"),
        "{instructions}"
    );
    for request in &requests[1..] {
        assert_eq!(request["input"][0], requests[0]["input"][0]);
    }
    assert_eq!(requests[0]["reasoning"]["effort"], "high");
    assert_eq!(requests[1]["reasoning"]["effort"], "medium");
    assert!(requests[2].get("reasoning").is_none());
    assert_eq!(requests[3]["reasoning"]["effort"], "high");
    assert!(requests[3]["input"].to_string().contains("second"));
}
