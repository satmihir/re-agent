use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn escaped_message_fits_and_the_next_socket_request_remains_aligned() {
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_reagent"))
            .args(["serve", "--model", "gpt-6.1-sol", "--agents=false"])
            .current_dir(root.path())
            .env("HOME", root.path())
            .env("XDG_CACHE_HOME", root.path().join("cache"))
            .env("OPENAI_API_KEY", "offline-fixture")
            .env("REAGENT_OPENAI_BASE_URL", "http://127.0.0.1:9/v1")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut ready = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    let ready: Value = serde_json::from_str(&ready).unwrap();
    let mut socket = UnixStream::connect(ready["socket"].as_str().unwrap()).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let text = format!("x{}", "\t".repeat(6 * 1024 * 1024));
    let request = json!({"method":"send_message", "params": {
        "request_id":"large", "text":text, "note":null
    }});
    let mut bytes = serde_json::to_vec(&request).unwrap();
    assert!(bytes.len() > 11 * 1024 * 1024);
    bytes.push(b'\n');
    socket.write_all(&bytes).unwrap();
    let mut reader = BufReader::new(socket.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    assert!(reply.get("ok").is_some(), "{reply}");

    socket
        .write_all(b"{\"method\":\"get_snapshot\"}\n")
        .unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    assert!(reply.get("ok").is_some(), "{reply}");

    let mut oversized = UnixStream::connect(ready["socket"].as_str().unwrap()).unwrap();
    oversized
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    oversized
        .set_write_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let chunk = vec![b' '; 1024 * 1024];
    for _ in 0..64 {
        oversized.write_all(&chunk).unwrap();
    }
    oversized.write_all(b" ").unwrap();
    let mut oversized = BufReader::new(oversized);
    line.clear();
    oversized.read_line(&mut line).unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(reply["error"]["code"], "invalid_argument");
    line.clear();
    assert_eq!(oversized.read_line(&mut line).unwrap(), 0);
}
