use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn anthropic_search_results_follow_their_tool_use_ids() {
    for scenario in 0..4 {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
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
            assert!(headers.starts_with("post /v1/messages "));
            let length: usize = headers
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            socket.read_exact(&mut vec![0; length]).unwrap();
            let first = json!({"type":"web_search_tool_result","tool_use_id":"a","content":{"type":"web_search_tool_result_error","error_code":"too_many_requests"}});
            let mut second = json!({"type":"web_search_tool_result","tool_use_id":"b","content":[{"type":"web_search_result","url":"https://ocean.example/","title":"Ocean","encrypted_content":"opaque","page_age":null}]});
            if scenario == 2 {
                second["tool_use_id"] = json!("unknown");
            }
            if scenario == 3 {
                second["tool_use_id"] = json!("a");
            }
            let results = if scenario == 1 {
                vec![second, first]
            } else {
                vec![first, second]
            };
            let mut content = vec![
                json!({"type":"server_tool_use","id":"a","name":"web_search","input":{"query":"volcano"}}),
                json!({"type":"server_tool_use","id":"b","name":"web_search","input":{"query":"ocean"}}),
            ];
            content.extend(results);
            content.push(json!({"type":"text","text":"Ocean result","citations":[{"type":"web_search_result_location","url":"https://ocean.example/","title":"Ocean","encrypted_index":"opaque","cited_text":"Ocean result"}]}));
            let body = json!({"id":"m","type":"message","role":"assistant","model":"claude-haiku-5-5","stop_reason":"end_turn","content":content,"usage":{"input_tokens":5,"output_tokens":2}}).to_string();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let trace = dir.path().join("events.jsonl");
        let output = Command::new(env!("CARGO_BIN_EXE_reagent"))
            .env_clear()
            .env("HOME", dir.path())
            .env("XDG_CONFIG_HOME", dir.path().join("config"))
            .env("ANTHROPIC_API_KEY", "fixture-key")
            .env("REAGENT_ANTHROPIC_BASE_URL", endpoint)
            .current_dir(dir.path())
            .args([
                "run",
                "--model",
                "claude-haiku-5-5",
                "--no-project-instructions",
                "--web-search",
                "--trace-file",
            ])
            .arg(&trace)
            .arg("hello")
            .output()
            .unwrap();
        server.join().unwrap();
        if scenario >= 2 {
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr)
                .contains("web search result without its search"));
            continue;
        }
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "Ocean result"
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains("Ocean · https://ocean.example/"));
        let events: Vec<Value> = std::fs::read_to_string(trace)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let accepted = events
            .iter()
            .find(|event| event["type"] == "model.accepted")
            .unwrap();
        assert_eq!(
            accepted["data"]["blocks"][0]["search"],
            json!({"query":"volcano","error":"too_many_requests"})
        );
        assert_eq!(
            accepted["data"]["blocks"][1]["search"],
            json!({"query":"ocean","sources":[{"url":"https://ocean.example/","title":"Ocean"}]})
        );
        let finished = events
            .iter()
            .find(|event| event["type"] == "run.finished")
            .unwrap();
        assert_eq!(
            finished["data"]["sources"],
            json!([{"url":"https://ocean.example/","title":"Ocean"}])
        );
    }
}
