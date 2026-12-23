use reagent::session_api::*;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};

#[test]
fn preview_keeps_incomplete_after_the_reader_catches_up() {
    const ROOT: &str = "REAGENT_INCOMPLETE_PREVIEW_ROOT";
    if let Some(root) = std::env::var_os(ROOT) {
        let api = open_session(SessionOptions {
            workspace: root.into(),
            model: Some("gpt-6.1-sol".into()),
            reasoning_effort: Some("low".into()),
            agents: false,
            read_only: true,
            checkpoint: false,
            tool_free: true,
            ..Default::default()
        })
        .unwrap();
        let run = api
            .send_message("one", b"hello", PlanMode::Keep)
            .unwrap()
            .run
            .unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        let mut cursor = None;
        let mut length = 0;
        loop {
            assert!(Instant::now() < end, "preview stalled at {length} bytes");
            let page = api.read_preview(&run, cursor, 1000, None).unwrap();
            assert!(!page.finished);
            length += page.text.len();
            cursor = Some(page.next);
            if page.searching {
                assert_eq!(length, 1 << 20);
                assert!(page.incomplete, "overflow must be reported: {page:?}");
                break;
            }
        }
        let page = api.read_preview(&run, cursor, 0, None).unwrap();
        assert!(
            page.incomplete,
            "caught-up preview must still report incomplete: {page:?}"
        );
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let (finished, done) = mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut header = Vec::new();
        while !header.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            header.push(byte[0]);
        }
        let size = String::from_utf8(header)
            .unwrap()
            .lines()
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().unwrap())
            })
            .unwrap();
        let mut body = vec![0; size];
        stream.read_exact(&mut body).unwrap();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let send = |stream: &mut std::net::TcpStream, value: serde_json::Value| {
            write!(
                stream,
                "event: {}\ndata: {}\n\n",
                value["type"].as_str().unwrap(),
                value
            )
            .unwrap();
            stream.flush().unwrap();
        };
        for _ in 0..64 {
            send(
                &mut stream,
                json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":"x".repeat(16384)}),
            );
        }
        send(
            &mut stream,
            json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":"overflow"}),
        );
        send(
            &mut stream,
            json!({"type":"response.web_search_call.searching","item_id":"ws","output_index":1}),
        );
        let _ = done.recv_timeout(Duration::from_secs(25));
    });
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "preview_keeps_incomplete_after_the_reader_catches_up",
            "--nocapture",
        ])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root.path())
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("OPENAI_API_KEY", "zq-preview-fixture")
        .env("REAGENT_OPENAI_BASE_URL", endpoint)
        .env("REAGENT_RESPONSE_IDLE_TIMEOUT", "20")
        .env(ROOT, root.path())
        .output()
        .unwrap();
    let _ = finished.send(());
    server.join().unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn panicking_host_tool_settles_the_run_without_replaying_or_hiding_effects() {
    const CHILD: &str = "REAGENT_HOST_PANIC_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root = tempfile::tempdir().unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "panicking_host_tool_settles_the_run_without_replaying_or_hiding_effects",
                "--nocapture",
            ])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", root.path())
            .env("XDG_CACHE_HOME", root.path().join("cache"))
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let script = root.path().join("host-script.json");
    let call = |id: &str, name: &str, args: serde_json::Value| json!({"kind":"tool_call","call":{"call_id":id,"name":name,"arguments":args.to_string()}});
    std::fs::write(&script, json!([
        {"blocks":[call("host", "application_action", json!({})), call("later", "write_file", json!({"path":"must-not-exist","content":"bad"}))]},
        {"blocks":[{"kind":"text","text":"unexpected continuation"}]}
    ]).to_string()).unwrap();
    let api = open_session(SessionOptions {
        workspace: root.path().into(),
        scripted: Some(script),
        checkpoint: false,
        agents: false,
        host_tools: vec![HostTool {
            name: "application_action".into(),
            description: "Perform a host action.".into(),
            input_schema: json!({"type":"object"}),
            read_only: false,
        }],
        ..Default::default()
    })
    .unwrap();
    let marker = root.path().join("host-effect");
    api.set_host_tools(move |_| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&marker)
            .unwrap()
            .write_all(b"partial action\n")
            .unwrap();
        panic!("HOST_PANIC_PRIVATE_SENTINEL")
    });
    let run = api
        .send_message("one", b"perform the action", PlanMode::Keep)
        .unwrap()
        .run
        .unwrap();
    let reader = api.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(reader.wait_run(&run));
    });
    let info = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("panicking callback stranded wait_run")
        .unwrap();
    let trace = std::fs::read_to_string(info.trace_path.unwrap()).unwrap();
    assert!(!trace.contains("HOST_PANIC_PRIVATE_SENTINEL"));
    let result = info.result.unwrap();
    assert_eq!(result.status, "effect_unknown");
    assert!(!result.reason.contains("HOST_PANIC_PRIVATE_SENTINEL"));
    assert_eq!(
        std::fs::read(root.path().join("host-effect")).unwrap(),
        b"partial action\n"
    );
    assert!(!root.path().join("must-not-exist").exists());
    let page = api.read_entries(None, 100).unwrap();
    let outcomes: Vec<_> = page
        .entries
        .into_iter()
        .filter_map(|entry| match entry.content {
            EntryContent::Tool { outcome, .. } => Some(outcome),
            _ => None,
        })
        .collect();
    assert_eq!(outcomes.len(), 2);
    assert_eq!(outcomes[0].effect.bytes, b"unknown");
    assert_eq!(outcomes[0].code.bytes, b"host_tool_panicked");
    assert!(!String::from_utf8_lossy(&outcomes[0].message.bytes)
        .contains("HOST_PANIC_PRIVATE_SENTINEL"));
    assert_eq!(outcomes[1].code.bytes, b"not_executed");
    api.change_session(
        "reset",
        api.get_snapshot().unwrap().revision,
        SessionChange::Reset,
    )
    .unwrap();
    let reader = api.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(reader.wait_command("reset"));
    });
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5))
            .expect("reset remained blocked")
            .unwrap()
            .state,
        CommandState::Applied
    );
    let next = api.get_replacement().unwrap();
    let followup = next
        .send_message("two", b"continue", PlanMode::Keep)
        .unwrap()
        .run
        .unwrap();
    let reader = next.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(reader.wait_run(&followup));
    });
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5))
            .expect("follow-up remained blocked")
            .unwrap()
            .result
            .unwrap()
            .status,
        "completed"
    );
    next.close().unwrap();
    assert_eq!(
        std::fs::read(root.path().join("host-effect")).unwrap(),
        b"partial action\n"
    );
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(api.close());
    });
    rx.recv_timeout(Duration::from_secs(5))
        .expect("close remained blocked")
        .unwrap();
}
