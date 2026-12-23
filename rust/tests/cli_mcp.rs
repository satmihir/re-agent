use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const VERSION: &str = "2025-11-25";

fn config_path(home: &Path) -> PathBuf {
    let dir = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        home.join("config")
    };
    dir.join("reagent/mcp.json")
}

fn write_config(home: &Path, contents: &str) {
    let path = config_path(home);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn reagent(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_reagent"));
    cmd.env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .current_dir(home)
        .stdin(Stdio::null());
    cmd
}

#[test]
fn absent_user_config_ignores_project_config() {
    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join("mcp.json"), "not valid JSON").unwrap();
    fs::create_dir(home.path().join("reagent")).unwrap();
    fs::write(home.path().join("reagent/mcp.json"), "not valid JSON").unwrap();
    let output = reagent(home.path()).args(["mcp", "list"]).output().unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

#[test]
fn lists_in_alias_order_without_connections_tokens_or_ca_contents() {
    let home = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let http = format!("http://{addr}/mcp");
    let https = format!("https://{addr}/mcp");
    let missing_ca = home.path().join("missing-ca.pem");
    write_config(
        home.path(),
        &json!({"servers": {
            "notes": {"url": http, "description": "Meeting notes, read and append"},
            "external": {"url": https, "bearer_env": "MISSING_TOKEN"},
            "builds": {"url": https, "ca_file": missing_ca, "bearer_env": "BUILD_TOKEN"}
        }})
        .to_string(),
    );
    let output = reagent(home.path())
        .env("BUILD_TOKEN", "private-token-value")
        .args(["mcp", "list"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("builds\t{https}\ttls=custom-ca\tauth=bearer\nexternal\t{https}\ttls=native\tauth=bearer\nnotes\t{http}\ttls=none\tauth=anonymous\n")
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn validates_endpoint_policy_without_resolving_names() {
    let home = tempfile::tempdir().unwrap();
    for url in [
        "http://LOCALHOST:7331/mcp",
        "http://127.12.0.1/mcp",
        "http://[::1]:7331/mcp",
        "https://[fd00::1]/mcp",
        "https://192.168.1.10/mcp",
        "https://builds.office.example/mcp",
    ] {
        write_config(
            home.path(),
            &json!({"servers": {"one": {"url": url}}}).to_string(),
        );
        let output = reagent(home.path()).args(["mcp", "list"]).output().unwrap();
        assert!(output.status.success(), "{url}: {:?}", output.stderr);
    }
    for url in [
        "http://192.168.1.10/mcp",
        "http://[fd00::1]/mcp",
        "http://builds.office.example/mcp",
        "http://localhost./mcp",
        "http://127.1/mcp",
        "http://2130706433/mcp",
        "http://0177.0.0.1/mcp",
        "http://0x7f000001/mcp",
        "http://[0:0:0:0:0:0:0:1]/mcp",
        "http://%6cocalhost/mcp",
        "http:///localhost/mcp",
        "http:/remote.example/path://localhost/mcp",
        "http://localhost:/mcp",
        "http://localhost:0/mcp",
        "http://localhost\\remote.example/mcp",
        "https://0.0.0.0/mcp",
        "https://[::]/mcp",
        "https://224.0.0.1/mcp",
        "https://[ff02::1]/mcp",
        "https://169.254.0.1/mcp",
        "https://[fe80::1]/mcp",
        "https://[::ffff:127.0.0.1]/mcp",
        "https://*/mcp",
        "https://example.com/mcp?",
        "https://example.com/mcp#",
        "https://@example.com/mcp",
    ] {
        write_config(
            home.path(),
            &json!({"servers": {"one": {"url": url}}}).to_string(),
        );
        let output = reagent(home.path()).args(["mcp", "list"]).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{url}");
        assert!(output.stdout.is_empty(), "{url}");
    }
}

#[test]
fn rejects_bad_config_without_echoing_invalid_fields_or_partial_output() {
    let home = tempfile::tempdir().unwrap();
    let long = format!(
        r#"{{"servers":{{"a":{{"url":"https://localhost","description":"{}"}}}}}}"#,
        "x".repeat(201)
    );
    for config in [
        r#"{"servers":{},"servers":{}}"#,
        r#"{"servers":{"a":{"url":"https://localhost"},"\u0061":{"url":"https://localhost"}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","url":"https://localhost"}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","ca_file":null}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","bearer_env":null}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","read_only_tools":["*"]}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","read_only_tools":["get","get"]}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","read_only_tools":true}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","description":null}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","description":" "}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","description":"one\nDO-NOT-PRINT"}}}"#,
        &long,
        r#"[{"a":{"url":"https://localhost"}}]"#,
        r#"{"servers":{"a":["https://localhost"]}}"#,
        r#"{"servers":[]}"#,
        r#"{}"#,
        r#"{"servers":{}} {}"#,
        r#"{"servers":{"A":{"url":"https://localhost"}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","DO-NOT-PRINT":"secret"}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","tools":["DO-NOT-PRINT"]}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","token":"DO-NOT-PRINT"}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost"},"z":{"url":"https://user:DO-NOT-PRINT@example.com"}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","ca_file":"DO-NOT-PRINT"}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost","bearer_env":"DO-NOT-PRINT"}}}"#,
        r#"{"servers":{"a":{"url":"http://localhost","bearer_env":"TOKEN"}}}"#,
        r#"{"servers":{"a":{"url":"http://localhost","ca_file":"/ca.pem"}}}"#,
        r#"{"servers":{"a":{"url":"https://localhost/\u001bDO-NOT-PRINT"}}}"#,
    ] {
        write_config(home.path(), config);
        let output = reagent(home.path()).args(["mcp", "list"]).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{config}");
        assert!(output.stdout.is_empty(), "{config}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("mcp.json"), "{error}");
        assert!(!error.contains("DO-NOT-PRINT"), "{error}");
    }
}

#[test]
fn help_lists_inspect_and_inspect_requires_a_configured_alias() {
    let home = tempfile::tempdir().unwrap();
    let output = reagent(home.path()).args(["help", "mcp"]).output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("reagent mcp list") && help.contains("reagent mcp inspect NAME"));
    let output = reagent(home.path())
        .args(["mcp", "inspect", "one"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8(output.stderr)
        .unwrap()
        .contains("not configured"));
}

fn listener() -> TcpListener {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    socket
}

fn accept(listener: &TcpListener) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                return socket;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("accept MCP fixture: {e}"),
        }
    }
}

fn request(stream: &mut impl Read) -> (String, Value) {
    let mut reader = BufReader::new(stream);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert_ne!(
            reader.read_line(&mut headers).unwrap(),
            0,
            "incomplete MCP request"
        );
    }
    let length = headers
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .map_or(0, |s| s.parse().unwrap());
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).unwrap();
    (
        headers,
        if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        },
    )
}

fn response(stream: &mut impl Write, status: &str, headers: &str, body: &[u8]) {
    write!(
        stream,
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .unwrap();
    stream.write_all(body).unwrap();
    stream.flush().unwrap();
}

fn rpc(stream: &mut impl Write, headers: &str, id: &Value, result: Value) {
    let body = json!({"jsonrpc":"2.0", "id": id, "result":result});
    response(
        stream,
        "200 OK",
        &format!("Content-Type: application/json\r\n{headers}"),
        body.to_string().as_bytes(),
    );
}

fn initialized() -> Value {
    json!({"protocolVersion": VERSION, "capabilities":{"tools":{}}, "serverInfo":{"name":"fixture", "version":"1"}, "instructions":"never display fixture instructions"})
}

fn tool(name: &str, description: &str) -> Value {
    json!({"name":name, "description":description, "inputSchema":{"type":"object"}})
}

fn chunk(stream: &mut impl Write, data: &[u8]) {
    write!(stream, "{:x}\r\n", data.len()).unwrap();
    stream.write_all(data).unwrap();
    stream.write_all(b"\r\n").unwrap();
    stream.flush().unwrap();
}

#[test]
fn inspect_negotiates_and_lists_stateful_tools_without_following_proxy() {
    let home = tempfile::tempdir().unwrap();
    let origin = listener();
    let mac_or_linux_loopback = format!("localhost:{}", origin.local_addr().unwrap().port());
    let proxy = listener();
    let proxy_url = format!("http://{}", proxy.local_addr().unwrap());
    write_config(
        home.path(),
        &json!({"servers":{
            "local":{"url":format!("http://{mac_or_linux_loopback}/mcp%20api")},
            "unused":{"url":proxy_url,"ca_file":"/never-read-this.pem","bearer_env":"UNSET"}
        }})
        .to_string(),
    );
    let server = thread::spawn(move || {
        let post = |stream: &mut TcpStream, session: bool| {
            let (headers, message) = request(stream);
            assert!(headers.starts_with("POST /mcp%20api HTTP/1.1\r\n"));
            assert!(headers.contains(&format!("host: {mac_or_linux_loopback}\r\n")));
            assert!(headers.contains("accept: application/json, text/event-stream\r\n"));
            assert!(headers.contains("content-type: application/json\r\n"));
            assert!(headers.contains("accept-encoding: identity\r\n"));
            assert!(!headers.contains("authorization:"));
            assert_eq!(
                headers.contains("mcp-session-id: private-fixture-session\r\n"),
                session
            );
            assert_eq!(
                headers.contains(&format!("mcp-protocol-version: {VERSION}\r\n")),
                session
            );
            assert_eq!(message["jsonrpc"], "2.0");
            message
        };
        let mut init = accept(&origin);
        let first = post(&mut init, false);
        assert_eq!(first["method"], "initialize");
        assert_eq!(first["params"]["protocolVersion"], VERSION);
        assert_eq!(first["params"]["capabilities"], json!({}));
        rpc(
            &mut init,
            "Mcp-Session-Id: private-fixture-session\r\n",
            &first["id"],
            initialized(),
        );

        let mut notification = accept(&origin);
        let message = post(&mut notification, true);
        assert_eq!(message["method"], "notifications/initialized");
        assert!(message.get("id").is_none());
        response(&mut notification, "202 Accepted", "", b"");

        let mut list = accept(&origin);
        let page = post(&mut list, true);
        assert_eq!(page["method"], "tools/list");
        assert_eq!(page["params"], json!({}));
        assert_ne!(page["id"], first["id"]);
        list.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
        chunk(&mut list, b"\xef\xbb\xbf: comment\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"ping\",\"id\":\"server-ping\"}\r\n\r");
        chunk(&mut list, b"\n");
        let mut pong = accept(&origin);
        assert_eq!(
            post(&mut pong, true),
            json!({"jsonrpc":"2.0","id":"server-ping","result":{}})
        );
        response(&mut pong, "202 Accepted", "", b"");
        chunk(
            &mut list,
            b"data: {\"jsonrpc\":\"2.0\",\"method\":\"sampling/createMessage\",\"id\":7}\n\n",
        );
        let mut rejected = accept(&origin);
        let rejection = post(&mut rejected, true);
        assert_eq!(rejection["id"], 7);
        assert_eq!(rejection["error"]["code"], -32601);
        response(&mut rejected, "202 Accepted", "", b"");
        let event = format!(
            "data: {{\"jsonrpc\":\"2.0\",\"id\":{},\rdata: \"result\":{} }}\r\r",
            page["id"],
            json!({"tools":[tool("Zeta", "café\u{1b}\u{202e} private-fixture-session")],"nextCursor":"last"})
        );
        let split = event.find('é').unwrap() + 1;
        chunk(&mut list, &event.as_bytes()[..split]);
        chunk(&mut list, &event.as_bytes()[split..]);
        // Leave the SSE connection open so waiting for EOF would deadlock pagination.
        let mut next = accept(&origin);
        let last = post(&mut next, true);
        assert_eq!(last["method"], "tools/list");
        assert_eq!(last["params"], json!({"cursor":"last"}));
        assert_ne!(last["id"], page["id"]);
        assert_ne!(last["id"], first["id"]);
        rpc(
            &mut next,
            "",
            &last["id"],
            json!({"tools":[tool("alpha", "last page")]}),
        );
        let mut delete = accept(&origin);
        let (headers, body) = request(&mut delete);
        assert!(headers.starts_with("DELETE /mcp%20api HTTP/1.1\r\n"));
        assert!(headers.contains("mcp-session-id: private-fixture-session\r\n"));
        assert!(headers.contains(&format!("mcp-protocol-version: {VERSION}\r\n")));
        assert!(body.is_null());
        response(&mut delete, "405 Method Not Allowed", "", b"");
        assert_eq!(
            origin.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    });
    let output = reagent(home.path())
        .env("HTTP_PROXY", &proxy_url)
        .env("ALL_PROXY", &proxy_url)
        .args(["mcp", "inspect", "local"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    server.join().unwrap();
    assert_eq!(
        proxy.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert!(output.stderr.is_empty());
    assert_eq!(String::from_utf8(output.stdout).unwrap(), format!("MCP protocol {VERSION}\n\"Zeta\"\t\"café\\x1b\\u202e [redacted]\"\n\"alpha\"\t\"last page\"\n"));
}

#[test]
fn inspect_never_follows_redirects_or_repeats_auth_rejection() {
    for status in ["307 Temporary Redirect", "401 Unauthorized"] {
        let home = tempfile::tempdir().unwrap();
        let origin = listener();
        let other = listener();
        let url = format!("http://{}/mcp", origin.local_addr().unwrap());
        write_config(
            home.path(),
            &json!({"servers":{"local":{"url":url}}}).to_string(),
        );
        let location = format!(
            "Location: http://{}/mcp\r\nWWW-Authenticate: Bearer realm=\"private-challenge\"\r\n",
            other.local_addr().unwrap()
        );
        let server = thread::spawn(move || {
            let mut stream = accept(&origin);
            let (_, message) = request(&mut stream);
            assert_eq!(message["method"], "initialize");
            response(&mut stream, status, &location, b"private-response-body");
            origin
        });
        let output = reagent(home.path())
            .args(["mcp", "inspect", "local"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(&status[..3]), "{error}");
        assert!(!error.contains("private-"));
        assert_eq!(
            server.join().unwrap().accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(
            other.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

const CERT: &[u8] = include_bytes!("provider_proxy/cert.pem");
const KEY: &[u8] = include_bytes!("provider_proxy/key.pem");
const UNRELATED_CA: &str = "-----BEGIN CERTIFICATE-----
MIIBnDCCAUGgAwIBAgIUGqHURefkv7R5CBD8PweZqwtQwSYwCgYIKoZIzj0EAwIw
IjEgMB4GA1UEAwwXVW5yZWxhdGVkIE1DUCBUZXN0IFJvb3QwIBcNMjYxMjIxMDQ0
MzMyWhgPMjEyNjExMjcwNDQzMzJaMCIxIDAeBgNVBAMMF1VucmVsYXRlZCBNQ1Ag
VGVzdCBSb290MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEhOgV8ZR7+qRkzeBA
KPEhwwQ5jZVY4HhoE0y/QIqCKMJqpU95tEUrMa4xJZv+TakhPjFz7ex2qtwGdAHa
Bg16xaNTMFEwHQYDVR0OBBYEFH/2I0sk1a8h4HN8SkoHpLkBna8qMB8GA1UdIwQY
MBaAFH/2I0sk1a8h4HN8SkoHpLkBna8qMA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZI
zj0EAwIDSQAwRgIhAMKM9E4DfeXAfbUTXnnqObkRbLI1ms+Lv51wsfV0m6N0AiEA
0IK88+ihVTiYvnKStyic+1vkMm+cleIN/Tgx5aWIyoc=
-----END CERTIFICATE-----\n";

#[test]
fn inspect_verifies_tls_name_and_uses_only_configured_roots() {
    for (host, ca, success) in [
        ("127.0.0.1", Some(CERT), true),
        ("127.0.0.1", None, true),
        ("127.0.0.1", Some(UNRELATED_CA.as_bytes()), false),
        ("localhost", Some(CERT), false), // The fixture's SAN does not include localhost.
    ] {
        let home = tempfile::tempdir().unwrap();
        let origin = listener();
        let proxy = listener();
        let url = format!("https://{host}:{}/mcp", origin.local_addr().unwrap().port());
        let default = home.path().join("native.pem");
        fs::write(&default, CERT).unwrap();
        let mut entry = json!({"url":url,"bearer_env":"MCP_TEST_TOKEN"});
        if let Some(ca) = ca {
            let pem = home.path().join("custom.pem");
            fs::write(&pem, ca).unwrap();
            entry["ca_file"] = json!(pem);
        }
        write_config(home.path(), &json!({"servers":{"local":entry}}).to_string());
        let server = thread::spawn(move || {
            let config = Arc::new(
                rustls::ServerConfig::builder()
                    .with_no_client_auth()
                    .with_single_cert(
                        vec![CertificateDer::from_pem_slice(CERT).unwrap()],
                        PrivateKeyDer::from_pem_slice(KEY).unwrap(),
                    )
                    .unwrap(),
            );
            let connect = || {
                rustls::StreamOwned::new(
                    rustls::ServerConnection::new(config.clone()).unwrap(),
                    accept(&origin),
                )
            };
            if !success {
                assert!(
                    connect().read(&mut [0; 1]).is_err(),
                    "client sent application data despite invalid TLS"
                );
                return origin;
            }
            for method in ["initialize", "notifications/initialized", "tools/list"] {
                let mut stream = connect();
                let (headers, body) = request(&mut stream);
                assert!(headers.contains("authorization: Bearer secret.fixture-token\r\n"));
                assert!(
                    !headers.contains("proxy-authorization:")
                        && !headers.contains("mcp-session-id:")
                );
                assert_eq!(body["method"], method);
                match method {
                    "initialize" => rpc(&mut stream, "", &body["id"], initialized()),
                    "tools/list" => rpc(
                        &mut stream,
                        "",
                        &body["id"],
                        json!({"tools":[tool("find", "Echo secret.fixture-token")]}),
                    ),
                    _ => response(&mut stream, "202 Accepted", "", b""),
                }
                stream.conn.send_close_notify();
                let _ = stream.flush();
            }
            origin
        });
        let output = reagent(home.path())
            .env("SSL_CERT_FILE", &default)
            .env(
                "HTTPS_PROXY",
                format!("http://{}", proxy.local_addr().unwrap()),
            )
            .env("MCP_TEST_TOKEN", "secret.fixture-token")
            .args(["mcp", "inspect", "local"])
            .output()
            .unwrap();
        let error = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.success(), success, "{host}: {error}");
        assert!(!error.contains("secret.fixture-token"));
        if success {
            assert_eq!(
                String::from_utf8(output.stdout).unwrap(),
                format!("MCP protocol {VERSION}\n\"find\"\t\"Echo [redacted]\"\n")
            );
        } else {
            assert!(
                output.stdout.is_empty() && error.contains("CA trust"),
                "{error}"
            );
        }
        assert_eq!(
            server.join().unwrap().accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[test]
fn inspect_rejects_bad_credentials_before_connecting() {
    let home = tempfile::tempdir().unwrap();
    let origin = listener();
    write_config(home.path(), &json!({"servers":{"local":{
        "url":format!("https://{}/mcp", origin.local_addr().unwrap()), "bearer_env":"MCP_TEST_TOKEN"
    }}}).to_string());
    for token in [None, Some(""), Some("unprintable secret\n")] {
        let mut cmd = reagent(home.path());
        if let Some(value) = token {
            cmd.env("MCP_TEST_TOKEN", value);
        }
        let output = cmd.args(["mcp", "inspect", "local"]).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.contains("MCP_TEST_TOKEN") && !error.contains("unprintable"),
            "{error}"
        );
    }
    assert_eq!(
        origin.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn inspect_rejects_invalid_discovery_without_partial_output() {
    for (scenario, expected) in [
        ("version", "did not negotiate"),
        ("notification", "empty HTTP 202"),
        ("not-result", "not HTTP 202"),
        ("wrong-id", "ID did not match"),
        ("cursor-cycle", "cursor cycle"),
        ("depth", "depth limit"),
        ("response-size", "response limit"),
        ("tool-count", "tool limit"),
        ("page-count", "page limit"),
    ] {
        let home = tempfile::tempdir().unwrap();
        let origin = listener();
        write_config(home.path(), &json!({"servers":{"local":{"url":format!("http://{}/mcp",origin.local_addr().unwrap())}}}).to_string());
        let server = thread::spawn(move || {
            let mut init = accept(&origin);
            let (_, init_msg) = request(&mut init);
            let mut result = initialized();
            if scenario == "version" {
                result["protocolVersion"] = json!("private-unsupported-version");
            }
            rpc(&mut init, "", &init_msg["id"], result);
            if scenario == "version" {
                return;
            }
            let mut notification = accept(&origin);
            assert_eq!(
                request(&mut notification).1["method"],
                "notifications/initialized"
            );
            let data: &[u8] = if scenario == "notification" {
                b"unexpected body"
            } else {
                b""
            };
            response(&mut notification, "202 Accepted", "", data);
            if scenario == "notification" {
                return;
            }
            let mut list = accept(&origin);
            let (_, msg) = request(&mut list);
            let id = &msg["id"];
            match scenario {
                "not-result" => response(&mut list, "202 Accepted", "", b""),
                "wrong-id" => rpc(&mut list, "", &init_msg["id"], json!({"tools":[]})),
                "cursor-cycle" => {
                    rpc(
                        &mut list,
                        "",
                        id,
                        json!({"tools":[tool("ready","not yet publishable")],"nextCursor":"repeat"}),
                    );
                    let mut next = accept(&origin);
                    let (_, msg) = request(&mut next);
                    assert_eq!(msg["params"], json!({"cursor":"repeat"}));
                    rpc(
                        &mut next,
                        "",
                        &msg["id"],
                        json!({"tools":[],"nextCursor":"repeat"}),
                    );
                }
                "depth" => {
                    let deep = format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"tools\":[],\"metadata\":{}}}}}", "[".repeat(65) + &"]".repeat(65));
                    response(
                        &mut list,
                        "200 OK",
                        "Content-Type: application/json\r\n",
                        deep.as_bytes(),
                    );
                }
                "response-size" => {
                    // The client may close after reaching the limit, before the last write.
                    list.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2097153\r\n\r\n").unwrap();
                    let _ = list.write_all(&vec![b' '; 2 * 1024 * 1024 + 1]);
                }
                "tool-count" => rpc(
                    &mut list,
                    "",
                    id,
                    json!({"tools":vec![tool("find", "");1001]}),
                ),
                "page-count" => {
                    rpc(&mut list, "", id, json!({"tools":[],"nextCursor":"0"}));
                    for page in 1..32 {
                        let mut next = accept(&origin);
                        let (_, msg) = request(&mut next);
                        assert_eq!(msg["params"], json!({"cursor":(page - 1).to_string()}));
                        rpc(
                            &mut next,
                            "",
                            &msg["id"],
                            json!({"tools":[],"nextCursor":page.to_string()}),
                        );
                    }
                }
                _ => unreachable!(),
            }
        });
        let output = reagent(home.path())
            .args(["mcp", "inspect", "local"])
            .output()
            .unwrap();
        server.join().unwrap();
        assert_eq!(output.status.code(), Some(2), "{scenario}");
        assert!(output.stdout.is_empty(), "{scenario}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(expected), "{scenario}: {error}");
        assert!(!error.contains("private-unsupported-version"), "{error}");
    }
}
