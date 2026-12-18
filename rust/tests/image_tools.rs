use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::io::{Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

fn png(color: [u8; 4]) -> Vec<u8> {
    let pixels = image::RgbaImage::from_pixel(16, 12, image::Rgba(color));
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn request(listener: &TcpListener) -> (TcpStream, String, Vec<u8>) {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("accept image fixture: {error}"),
        }
        assert!(Instant::now() < deadline, "image request was not received");
        std::thread::sleep(Duration::from_millis(5));
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut headers = Vec::new();
    while !headers.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        headers.push(byte[0]);
    }
    let headers = String::from_utf8(headers).unwrap().to_lowercase();
    let length: usize = headers
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .unwrap()
        .parse()
        .unwrap();
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).unwrap();
    (stream, headers, bytes)
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}

fn openai_reply(call: Option<(&str, &str, Value)>) -> String {
    let output = match call {
        Some((id, name, args)) => {
            json!([{"type":"function_call", "id":id, "call_id":id, "name":name, "arguments":args.to_string()}])
        }
        None => {
            json!([{"type":"message", "role":"assistant", "content":[{"type":"output_text", "text":"image workflow complete"}]}])
        }
    };
    let event = json!({"type":"response.completed", "response":{"id":"response-local", "status":"completed", "output":output}});
    format!("data: {event}\n\n")
}

fn model_reply(stream: &mut TcpStream, call: Option<(&str, &str, Value)>) {
    respond(stream, "200 OK", &openai_reply(call));
}

fn command(root: &Path, endpoint: &str, model: &str, key: bool) -> Command {
    let config = root.join(if cfg!(target_os = "macos") {
        "Library/Application Support"
    } else {
        "config"
    });
    let credentials = config.join("reagent");
    std::fs::create_dir_all(&credentials).unwrap();
    std::fs::set_permissions(&credentials, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = credentials.join("chatgpt.json");
    std::fs::write(&path, json!({"client_id":"local-client", "access_token":"local-oauth", "refresh_token":"local-refresh", "scope":"chatgpt.tokens.use.direct", "expires_at":chrono::Utc::now().timestamp()+3600}).to_string()).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_reagent"));
    command
        .env_clear()
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", config)
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("REAGENT_OPENAI_BASE_URL", endpoint)
        .env("REAGENT_OPENAI_AUTH_ISSUER", endpoint)
        .env("REAGENT_ANTHROPIC_BASE_URL", endpoint)
        .env("REAGENT_GEMINI_BASE_URL", endpoint)
        .env("REAGENT_JEV_BASE_URL", endpoint)
        .env("REAGENT_RESPONSE_HEADER_TIMEOUT", "2")
        .env("REAGENT_RESPONSE_IDLE_TIMEOUT", "2")
        .current_dir(root)
        .args([
            "run",
            "--model",
            model,
            "--no-project-instructions",
            "--trace-file",
        ])
        .arg(root.join("events.jsonl"));
    if key {
        command.env("OPENAI_API_KEY", "local-image-key");
    }
    command
}

#[test]
fn generated_and_edited_artifacts_are_pixels_in_the_next_chatgpt_request() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let original = png([0, 0, 255, 255]);
    let edited = png([255, 0, 0, 255]);
    let generated_reply = original.clone();
    let edited_reply = edited.clone();
    let server = std::thread::spawn(move || {
        for index in 0..6 {
            let (mut stream, headers, bytes) = request(&listener);
            if index == 1 || index == 3 {
                assert!(headers.contains("authorization: bearer local-image-key\r\n"));
                assert!(!headers.contains("local-oauth"));
                if index == 1 {
                    assert!(headers.starts_with("post /images/generations "));
                    let body: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(
                        body,
                        json!({"model":"gpt-image-2.6-flare","prompt":"a blue circle","n":1,"quality":"auto","size":"auto","output_format":"png"})
                    );
                } else {
                    assert!(headers.starts_with("post /images/edits "));
                    assert!(headers.contains("content-type: multipart/form-data;"));
                    let multipart = String::from_utf8_lossy(&bytes);
                    for (name, value) in [
                        ("model", "gpt-image-2.6-flare"),
                        ("n", "1"),
                        ("quality", "auto"),
                        ("size", "auto"),
                        ("output_format", "png"),
                    ] {
                        assert!(multipart.contains(&format!("name=\"{name}\"\r\n\r\n{value}\r\n")));
                    }
                    assert!(bytes
                        .windows(generated_reply.len())
                        .any(|part| part == generated_reply));
                }
                let image = if index == 1 {
                    &generated_reply
                } else {
                    &edited_reply
                };
                respond(&mut stream, "200 OK", &json!({"data":[{"b64_json":STANDARD.encode(image)}], "usage":{"total_tokens":42}}).to_string());
                continue;
            }
            assert!(headers.starts_with("post /responses "));
            assert!(headers.contains("authorization: bearer local-oauth\r\n"));
            assert!(!headers.contains("local-image-key"));
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            let outputs: Vec<_> = body["input"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| item["type"] == "function_call_output")
                .collect();
            assert_eq!(
                outputs.len(),
                match index {
                    0 => 0,
                    2 => 1,
                    4 => 2,
                    _ => 3,
                }
            );
            for output in outputs {
                let parts = output["output"]
                    .as_array()
                    .expect("image outputs are structured, not JSON strings");
                assert_eq!(parts[0]["type"], "input_text");
                let pixels = parts
                    .iter()
                    .find(|part| part["type"] == "input_image")
                    .unwrap();
                let url = pixels["image_url"].as_str().unwrap();
                let bytes = STANDARD
                    .decode(url.strip_prefix("data:image/png;base64,").unwrap())
                    .unwrap();
                let decoded = image::load_from_memory(&bytes).unwrap();
                assert_eq!((decoded.width(), decoded.height()), (16, 12));
            }
            let call = match index {
                0 => Some((
                    "generate",
                    "generate_image",
                    json!({"prompt":"a blue circle", "output_path":"generated.png"}),
                )),
                2 => Some((
                    "edit",
                    "generate_image",
                    json!({"prompt":"make the circle red", "output_path":"edited.png", "reference_image_paths":["generated.png"]}),
                )),
                4 => Some(("view", "view_image", json!({"path":"edited.png"}))),
                _ => None,
            };
            model_reply(&mut stream, call);
        }
    });
    let output = command(&root, &endpoint, "gpt-6.1-sol", true)
        .arg("Create an image, revise it, and inspect the result.")
        .output()
        .unwrap();
    server.join().unwrap();
    assert_workflow_complete(output);
    assert_eq!(std::fs::read(root.join("generated.png")).unwrap(), original);
    assert_eq!(std::fs::read(root.join("edited.png")).unwrap(), edited);
    let trace = std::fs::read_to_string(root.join("events.jsonl")).unwrap();
    for forbidden in [
        "local-oauth",
        "local-image-key",
        &STANDARD.encode(&original),
        &STANDARD.encode(&edited),
    ] {
        assert!(
            !trace.contains(forbidden),
            "private image/credential data appeared in trace"
        );
    }
}

#[test]
fn missing_image_key_is_actionable_without_interrupting_chatgpt_inference() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for index in 0..2 {
            let (mut stream, headers, bytes) = request(&listener);
            assert!(
                headers.starts_with("post /responses "),
                "missing key must not contact the Images API"
            );
            assert!(headers.contains("authorization: bearer local-oauth\r\n"));
            if index == 1 {
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                let output = body["input"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|item| item["type"] == "function_call_output")
                    .unwrap();
                let outcome: Value =
                    serde_json::from_str(output["output"].as_str().unwrap()).unwrap();
                assert_eq!(outcome["code"], "credentials_required");
                assert_eq!(outcome["effect"], "none");
                assert!(outcome["message"]
                    .as_str()
                    .unwrap()
                    .contains("OPENAI_API_KEY"));
            }
            model_reply(
                &mut stream,
                (index == 0).then(|| {
                    (
                        "missing-key",
                        "generate_image",
                        json!({"prompt":"a circle", "output_path":"missing.png"}),
                    )
                }),
            );
        }
    });
    let output = command(&root, &endpoint, "gpt-6.1-sol", false)
        .arg("Create an image.")
        .output()
        .unwrap();
    server.join().unwrap();
    assert_workflow_complete(output);
    assert!(!root.join("missing.png").exists());
}

#[test]
fn viewing_obeys_tool_free_scope_and_generation_obeys_authority() {
    let directory = tempfile::tempdir().unwrap();
    for (provider, model, read_only, tool_free, agent, generate) in [
        ("openai", "gpt-6.1-sol", false, false, false, true),
        ("openai", "gpt-6.1-sol", true, false, false, false),
        ("openai", "gpt-6.1-sol", false, true, false, false),
        ("openai", "gpt-6.1-sol", false, false, true, true),
        ("openai", "gpt-6.1-sol", true, false, true, false),
        ("openai", "unverified-model", false, false, false, false),
        ("anthropic", "claude-haiku-5-5", false, false, false, true),
        ("anthropic", "claude-future", false, false, false, false),
        ("gemini", "gemini-4-hydrogen", false, false, false, false),
        ("scripted", "scripted", false, false, false, false),
    ] {
        let config = json!({"provider":provider,"model":model,"read_only":read_only,"tool_free":tool_free,"agent":agent,"workspace":directory.path()});
        let specs = reagent::tools::specs(&config);
        let names: Vec<_> = specs
            .as_array()
            .unwrap()
            .iter()
            .map(|spec| spec["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.contains(&"view_image"), !tool_free, "{config}");
        assert_eq!(names.contains(&"read_file"), !tool_free, "{config}");
        assert_eq!(names.contains(&"generate_image"), generate, "{config}");
        if !generate {
            let mut session = reagent::runtime::Session::new(config.clone()).unwrap();
            let outcome = reagent::tools::execute(
                &mut session.tools,
                &config,
                "generate_image",
                r#"{"prompt":"circle","output_path":"denied.png"}"#,
            )
            .unwrap();
            assert_eq!(outcome["ok"], false);
            assert_eq!(outcome["effect"], "none");
        }
    }
    let config =
        json!({"provider":"openai","model":"gpt-6.1-sol","plan":true,"workspace":directory.path()});
    let mut session = reagent::runtime::Session::new(config.clone()).unwrap();
    let outcome = reagent::tools::execute(
        &mut session.tools,
        &config,
        "generate_image",
        r#"{"prompt":"circle","output_path":"denied.png"}"#,
    )
    .unwrap();
    assert_eq!(outcome["ok"], false);
    assert_eq!(outcome["effect"], "none");
    assert!(!directory.path().join("denied.png").exists());
}

const SAMPLE_COLOR: [u8; 4] = [31, 120, 200, 255];

fn assert_workflow_complete(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"image workflow complete\n");
}

fn view_image_exchange(model: &str, path: &'static str, replies: [String; 2]) -> Value {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    std::fs::write(root.join("sample.png"), png(SAMPLE_COLOR)).unwrap();
    std::fs::write(root.join("note.txt"), "evidence from the text file").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        replies.map(|reply| {
            let (mut stream, headers, bytes) = request(&listener);
            assert!(headers.starts_with(path), "unexpected request: {headers}");
            respond(&mut stream, "200 OK", &reply);
            serde_json::from_slice::<Value>(&bytes).unwrap()
        })
    });
    let output = command(&root, &endpoint, model, true)
        .env("GEMINI_API_KEY", "local-gemini-key")
        .arg("Inspect sample.png and read note.txt.")
        .output()
        .unwrap();
    let [first, next] = server.join().unwrap();
    assert_workflow_complete(output);
    assert_eq!(first["model"], model);
    let tools = first["tools"].as_array().unwrap();
    assert!(tools.iter().any(|tool| tool["name"] == "view_image"));
    assert!(tools.iter().any(|tool| tool["name"] == "read_file"));
    assert!(!tools.iter().any(|tool| tool["name"] == "generate_image"));
    next
}

#[test]
fn view_image_sends_pixels_in_responses_for_an_uncataloged_model() {
    let body = view_image_exchange(
        "unverified-model",
        "post /responses ",
        [
            openai_reply(Some(("view", "view_image", json!({"path":"sample.png"})))),
            openai_reply(None),
        ],
    );
    let output = body["input"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == "view")
        .unwrap();
    let parts = output["output"].as_array().unwrap();
    assert_eq!(parts[0]["type"], "input_text");
    assert_eq!(parts[1]["type"], "input_image");
    let encoded = parts[1]["image_url"]
        .as_str()
        .unwrap()
        .strip_prefix("data:image/png;base64,")
        .unwrap();
    let outcome: Value = serde_json::from_str(parts[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(outcome["ok"], true, "{outcome}");
    let bytes = STANDARD.decode(encoded).unwrap();
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .unwrap()
        .into_rgba8();
    assert_eq!(decoded.dimensions(), (16, 12));
    assert!(decoded.pixels().all(|pixel| pixel.0 == SAMPLE_COLOR));
}

#[test]
fn gemini_view_image_returns_an_explicit_failure_without_pixels() {
    let model = "gemini-4-hydrogen";
    let reply = |steps, status| {
        json!({"id":"interaction-local","model":model,"status":status,"steps":steps,"usage":{"total_input_tokens":10,"total_output_tokens":5}}).to_string()
    };
    let body = view_image_exchange(
        model,
        "post /interactions ",
        [
            reply(
                json!([
                    {"type":"function_call","id":"view","name":"view_image","arguments":{"path":"sample.png"}},
                    {"type":"function_call","id":"read","name":"read_file","arguments":{"path":"note.txt"}}
                ]),
                "requires_action",
            ),
            reply(
                json!([{"type":"model_output","content":[{"type":"text","text":"image workflow complete"}]}]),
                "completed",
            ),
        ],
    );
    let input = body["input"].as_array().unwrap();
    let result = |id: &str| {
        input
            .iter()
            .find(|step| step["type"] == "function_result" && step["call_id"] == id)
            .unwrap()
    };
    let view = result("view");
    assert_eq!(view["is_error"], true);
    let parts = view["result"].as_array().unwrap();
    assert_eq!(parts.len(), 1, "no image or preview may be sent");
    assert_eq!(parts[0]["type"], "text");
    let outcome: Value = serde_json::from_str(parts[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(outcome["ok"], false);
    assert_eq!(outcome["code"], "image_delivery_unsupported");
    assert_eq!(outcome["effect"], "none");
    assert!(outcome["data"]["preview"].is_null());
    let message = outcome["message"].as_str().unwrap();
    assert!(message.contains("cannot deliver image pixels"), "{message}");
    let read = result("read");
    assert_eq!(read["is_error"], false);
    assert!(read["result"]
        .to_string()
        .contains("evidence from the text file"));
}
