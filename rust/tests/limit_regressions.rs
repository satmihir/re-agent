use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
};

#[test]
fn paused_search_respects_the_model_request_limit() {
    for (limit, expected_requests, expected_status) in [
        (1, 1, "limit_exceeded"),
        (2, 2, "completed"),
        (0, 2, "completed"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let count = Arc::new(AtomicUsize::new(0));
        let stopped = stop.clone();
        let requests = count.clone();
        let server = thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let (mut stream, _) = match listener.accept() {
                    Ok(stream) => stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::yield_now();
                        continue;
                    }
                    Err(e) => panic!("accept: {e}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut header = Vec::new();
                while !header.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    header.push(byte[0]);
                }
                let length: usize = String::from_utf8(header)
                    .unwrap()
                    .lines()
                    .find_map(|line| {
                        let (key, value) = line.split_once(':')?;
                        key.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse().unwrap())
                    })
                    .unwrap();
                let mut body = vec![0; length];
                stream.read_exact(&mut body).unwrap();
                let n = requests.fetch_add(1, Ordering::AcqRel);
                let content = if n == 0 {
                    json!([
                        {"type":"server_tool_use","id":"srv1","name":"web_search","input":{"query":"release"}},
                        {"type":"web_search_tool_result","tool_use_id":"srv1","content":[{"type":"web_search_result","url":"https://a.example/x","title":"A","encrypted_content":"ENC-A","page_age":null}]}
                    ])
                } else {
                    json!([{"type":"text","text":"SECOND REQUEST"}])
                };
                let reply = json!({"id":"m","type":"message","role":"assistant","model":"claude-haiku-5-5","stop_reason":if n==0 {"pause_turn"} else {"end_turn"},"content":content,"usage":{"input_tokens":5,"output_tokens":2}}).to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",reply.len()).unwrap();
            }
        });
        let trace = dir.path().join("trace.jsonl");
        let output = Command::new(env!("CARGO_BIN_EXE_reagent"))
            .current_dir(dir.path())
            .env("HOME", dir.path())
            .env("XDG_CACHE_HOME", dir.path().join("cache"))
            .env_remove("API_PROXY_URL")
            .env_remove("API_PROXY_PROVIDER")
            .env("ANTHROPIC_API_KEY", "fixture")
            .env("REAGENT_ANTHROPIC_BASE_URL", endpoint)
            .args([
                "run",
                "--model",
                "claude-haiku-5-5",
                "--web-search",
                "--max-steps",
                &limit.to_string(),
                "--trace-file",
            ])
            .arg(&trace)
            .arg("Find the release")
            .output()
            .unwrap();
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        assert_eq!(
            count.load(Ordering::Acquire),
            expected_requests,
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.success(), expected_status == "completed");
        let events: Vec<Value> = std::fs::read_to_string(trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(
            events
                .iter()
                .filter(|e| e["type"] == "model.requested")
                .count(),
            expected_requests
        );
        let finished = events.iter().find(|e| e["type"] == "run.finished").unwrap();
        assert_eq!(finished["data"]["status"], expected_status);
        assert_eq!(finished["data"]["steps"], expected_requests);
        assert_eq!(
            finished["data"]["usage"]["input_tokens"],
            5 * expected_requests
        );
        assert_eq!(
            finished["data"]["usage"]["output_tokens"],
            2 * expected_requests
        );
        assert_eq!(finished["data"]["web_searches"], 1);
    }
}
