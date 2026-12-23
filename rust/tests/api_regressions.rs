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
