use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn gemini_stream_retains_cumulative_usage_across_partial_updates() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/v1beta", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(error) => panic!("accept: {error}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut headers = Vec::new();
        while !headers.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            socket.read_exact(&mut byte).unwrap();
            headers.push(byte[0]);
        }
        let headers = String::from_utf8(headers).unwrap().to_ascii_lowercase();
        assert!(headers.starts_with("post /v1beta/interactions "));
        let length: usize = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        socket.read_exact(&mut vec![0; length]).unwrap();
        let events = [
            json!({"event_type":"interaction.created","interaction":{"id":"i","status":"in_progress","model":"gemini-4-hydrogen"}}),
            json!({"event_type":"step.start","index":0,"step":{"type":"thought"}}),
            json!({"event_type":"step.delta","index":0,"delta":{"type":"thought_signature","signature":"sig"}}),
            json!({"event_type":"step.stop","index":0,"usage":{"total_input_tokens":101,"total_output_tokens":9,"total_cached_tokens":23,"total_thought_tokens":2}}),
            json!({"event_type":"step.start","index":1,"step":{"type":"model_output"}}),
            json!({"event_type":"step.delta","index":1,"delta":{"type":"text","text":"Usage fixture done"}}),
            json!({"event_type":"step.stop","index":1,"usage":{"total_output_tokens":11}}),
            json!({"event_type":"interaction.completed","interaction":{"id":"i","status":"completed","usage":{"total_thought_tokens":3}}}),
        ];
        let body: String = events
            .iter()
            .map(|event| format!("data: {event}\n\n"))
            .collect();
        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    });
    let trace = dir.path().join("events.jsonl");
    let output = Command::new(env!("CARGO_BIN_EXE_reagent"))
        .env_clear()
        .env("HOME", dir.path())
        .env("XDG_CONFIG_HOME", dir.path().join("config"))
        .env("GEMINI_API_KEY", "fixture-key")
        .env("REAGENT_GEMINI_BASE_URL", endpoint)
        .current_dir(dir.path())
        .args([
            "run",
            "--model",
            "gemini-4-hydrogen",
            "--no-project-instructions",
            "--trace-file",
        ])
        .arg(&trace)
        .arg("hello")
        .output()
        .unwrap();
    server.join().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage fixture done"));
    let events: Vec<Value> = std::fs::read_to_string(trace)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let finished = events
        .iter()
        .find(|event| event["type"] == "run.finished")
        .unwrap();
    assert_eq!(
        finished["data"]["usage"],
        json!({"known":true,"input_tokens":101,"cached_input_tokens":23,"output_tokens":14,"reasoning_tokens":3})
    );
}
