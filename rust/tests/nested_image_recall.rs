use reagent::session_api::*;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Command,
    time::{Duration, Instant},
};

#[test]
fn nested_image_recalls_restore_and_retire_pixels() {
    use serde_json::Value;
    use std::io::Cursor;
    const ROOT: &str = "REAGENT_NESTED_IMAGE_ROOT";
    if let Some(root) = std::env::var_os(ROOT) {
        let api = open_session(SessionOptions {
            workspace: root.into(),
            model: Some("gpt-6.1-sol".into()),
            reasoning_effort: Some("low".into()),
            agents: false,
            read_only: true,
            checkpoint: false,
            ..Default::default()
        })
        .unwrap();
        let run = api
            .send_message("one", b"inspect", PlanMode::Keep)
            .unwrap()
            .run
            .unwrap();
        let result = api.wait_run(&run).unwrap().result.unwrap();
        assert_eq!(result.status, "completed", "{result:?}");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        8,
        8,
        image::Rgba([1, 50, 200, 255]),
    ))
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    for i in 0..30 {
        std::fs::write(root.path().join(format!("image{i}.png")), png.get_ref()).unwrap();
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut restored = false;
        let mut retired = false;
        let mut restored_again = false;
        for index in 0..34 {
            let end = Instant::now() + Duration::from_secs(15);
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(pair) => break pair,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < end, "request {index} missing");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("accept: {error}"),
                }
            };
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
            let length = String::from_utf8(header)
                .unwrap()
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut bytes = vec![0; length];
            stream.read_exact(&mut bytes).unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            let output = |id: &str| {
                body["input"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|v| v["type"] == "function_call_output" && v["call_id"] == id)
                    .unwrap()["output"]
                    .clone()
            };
            let has_pixels = |v: &Value| {
                v.as_array()
                    .is_some_and(|parts| parts.iter().any(|p| p["type"] == "input_image"))
            };
            if index == 22 {
                restored = has_pixels(&output("recall2"));
            }
            if index == 32 {
                let v = output("recall2");
                retired = !has_pixels(&v) && v.to_string().contains("retired from active context");
            }
            if index == 33 {
                restored_again = has_pixels(&output("recall3"));
            }
            let (id, name, args) = if index < 9 {
                (
                    format!("image{index}"),
                    "view_image",
                    json!({"path":format!("image{index}.png")}),
                )
            } else if index == 9 {
                ("recall1".into(), "recall", json!({"id":"image0"}))
            } else if index <= 20 {
                (
                    format!("image{}", index - 1),
                    "view_image",
                    json!({"path":format!("image{}.png", index - 1)}),
                )
            } else if index == 21 {
                ("recall2".into(), "recall", json!({"id":"recall1"}))
            } else if index <= 31 {
                (
                    format!("image{}", index - 2),
                    "view_image",
                    json!({"path":format!("image{}.png", index - 2)}),
                )
            } else if index == 32 {
                ("recall3".into(), "recall", json!({"id":"recall2"}))
            } else {
                ("done".into(), "", json!({}))
            };
            let output = if index == 33 {
                json!([{"type":"message","role":"assistant","content":[{"type":"output_text","text":"done"}]}])
            } else {
                json!([{"type":"function_call","id":id,"call_id":id,"name":name,"arguments":args.to_string()}])
            };
            let event = json!({"type":"response.completed","response":{"id":"fixture","status":"completed","model":"gpt-6.1-sol","output":output,"usage":{"input_tokens":10000,"output_tokens":10}}});
            let body = format!("data: {event}\n\n");
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
        (restored, retired, restored_again)
    });
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "nested_image_recalls_restore_and_retire_pixels",
            "--nocapture",
        ])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root.path())
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("OPENAI_API_KEY", "local-image-fixture")
        .env("REAGENT_OPENAI_BASE_URL", endpoint)
        .env(ROOT, root.path())
        .output()
        .unwrap();
    let observed = server.join().unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        observed,
        (true, true, true),
        "nested image must be restored, retired, and restored again"
    );
}
