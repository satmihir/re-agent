use reagent::session_api::*;
use reagent::session_socket::{call, socket_path, Request};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ROOT: &str = "REAGENT_SESSION_SOCKET_TEST_ROOT";

fn read_request(stream: &mut TcpStream) -> String {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut header = vec![];
    while !header.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        header.push(byte[0]);
    }
    let size = String::from_utf8(header)
        .unwrap()
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().unwrap())
        })
        .unwrap();
    let mut body = vec![0; size];
    stream.read_exact(&mut body).unwrap();
    String::from_utf8(body).unwrap()
}

/// Answer plays the model for one request: a body naming HOLD_ME is held open until the
/// client goes away, after writing `held` in the root; one whose latest words name ASK_ME is
/// a question; anything else gets "Done.".
fn answer(mut stream: TcpStream, root: &Path, stop: &AtomicBool) {
    let body = read_request(&mut stream);
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    if body.contains("ANNOTATION_FIXTURE") {
        answer_annotation(stream, root, stop, serde_json::from_str(&body).unwrap());
        return;
    }
    let text = if body.contains("ASK_ME") {
        "Still working on it."
    } else if body.contains("HOLD_ME") && !body.contains("FOLLOW_UP") {
        std::fs::write(root.join("held"), b"").unwrap();
        while !stop.load(Ordering::Acquire) && stream.write_all(b": held\n\n").is_ok() {
            std::thread::sleep(Duration::from_millis(10));
        }
        return;
    } else {
        "Done."
    };
    let output = json!([{"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}]);
    let response = json!({"id":"fixture","status":"completed","model":"gpt-6.1-sol","output":output,"usage":{"input_tokens":11,"output_tokens":3}});
    let event = json!({"type":"response.completed","response":response});
    let _ = write!(stream, "event: response.completed\ndata: {event}\n\n");
}

fn answer_annotation(mut stream: TcpStream, root: &Path, stop: &AtomicBool, body: Value) {
    let input = body["input"].as_array().unwrap();
    let tools = body["tools"].as_array().unwrap();
    let offered = tools.iter().any(|tool| tool["name"] == "suggest_reply");
    let text = |text| json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]});
    let commentary = |prose| {
        let mut item = text(prose);
        item["phase"] = json!("commentary");
        item
    };
    let call = |name, id, arguments| json!({"type":"function_call","status":"completed","call_id":id,"name":name,"arguments":arguments});
    let hint = |id, arguments| call("suggest_reply", id, arguments);
    let thought =
        json!({"type":"reasoning","id":"kept-thought","encrypted_content":"opaque-test-signature"});
    let latest = &input.last().unwrap()["content"][0]["text"];
    let output = if latest == "ANNOTATION_FIXTURE: one shot" {
        assert!(offered);
        vec![
            text("One request is enough."),
            hint("one-hint", r#"{"text":"Yes"}"#),
        ]
    } else if latest == "ANNOTATION_FIXTURE: phased" {
        assert!(offered);
        let mut final_answer = text("The checks passed.");
        final_answer["phase"] = json!("final_answer");
        vec![
            commentary("I’ll check."),
            final_answer,
            hint("phased-hint", r#"{"text":"Thanks"}"#),
        ]
    } else if latest == "ANNOTATION_FIXTURE: recovery" {
        if offered {
            vec![
                commentary("This discarded progress is not an answer."),
                hint("retry-hint", r#"{"text":"Yes"}"#),
            ]
        } else {
            assert_eq!(
                input
                    .iter()
                    .filter(|item| item["role"] == "user" && item["content"][0]["text"] == *latest)
                    .count(),
                1
            );
            assert!(!body.to_string().contains("retry-hint"));
            assert!(!body.to_string().contains("discarded progress"));
            vec![
                text("Recovered without an annotation."),
                hint("unoffered-hint", r#"{"text":"No"}"#),
            ]
        }
    } else if latest == "ANNOTATION_FIXTURE: opt-out commentary" {
        assert!(!offered);
        vec![commentary("Legacy reply behavior.")]
    } else if latest == "ANNOTATION_FIXTURE: repeated nonfinal" {
        let mut item = commentary("Still not a final answer.");
        if !offered {
            // Explicit final phase still cannot make a nonassistant message eligible.
            item["phase"] = json!("final_answer");
            item["role"] = json!("developer");
        }
        vec![item, hint("repeated-hint", r#"{"text":"Yes"}"#)]
    } else if latest == "ANNOTATION_FIXTURE: mixed" {
        assert!(offered);
        vec![
            thought.clone(),
            hint("discarded-hint", r#"{"text":"Not yet"}"#),
            call("read_file", "kept-call", r#"{"path":"fixture.txt"}"#),
        ]
    } else if latest == "ANNOTATION_FIXTURE: cancel" {
        assert!(offered);
        let item = hint("cancelled-hint", r#"{"text":"No"}"#);
        let event = json!({"type":"response.output_item.done","output_index":0,"item":item});
        write!(stream, "data: {event}\n\n").unwrap();
        std::fs::write(root.join("partial-annotation"), b"").unwrap();
        while !stop.load(Ordering::Acquire) && stream.write_all(b": held\n\n").is_ok() {
            std::thread::sleep(Duration::from_millis(10));
        }
        return;
    } else {
        let resumed = latest == "ANNOTATION_FIXTURE: resumed";
        assert_eq!(offered, !resumed);
        assert!(input.contains(&thought));
        let paired = input
            .windows(2)
            .find(|items| items[0]["call_id"] == "kept-call")
            .unwrap();
        assert_eq!(paired[0]["type"], "function_call");
        assert_eq!(paired[1]["type"], "function_call_output");
        assert_eq!(paired[1]["call_id"], "kept-call");
        assert!(paired[1]["output"]
            .as_str()
            .unwrap()
            .contains("readable fixture"));
        assert_eq!(
            input
                .iter()
                .filter(|item| item["type"] == "function_call"
                    || item["type"] == "function_call_output")
                .count(),
            2
        );
        assert!(!input.iter().any(|item| item["name"] == "suggest_reply"));
        if resumed {
            vec![text("Resumed with the real tool pair intact.")]
        } else {
            vec![
                text("The file says readable fixture."),
                hint("final-hint", r#"{"text":"Thanks"}"#),
            ]
        }
    };
    let event = json!({"type":"response.completed","response":{"status":"completed","output":output,"usage":{"input_tokens":11,"output_tokens":3}}});
    write!(stream, "data: {event}\n\n").unwrap();
}

/// Isolated runs the calling test in a child process with its own HOME, against a loopback
/// server playing the model. The root is under /tmp so a socket path stays short on macOS.
fn isolated(name: &str) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os(ROOT) {
        return Some(root.into());
    }
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let server = {
        let (stop, root) = (stop.clone(), root.path().to_path_buf());
        std::thread::spawn(move || {
            let mut answers = vec![];
            while !stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let (stop, root) = (stop.clone(), root.clone());
                        answers.push(std::thread::spawn(move || answer(stream, &root, &stop)));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
            for answer in answers {
                answer.join().unwrap();
            }
        })
    };
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root.path())
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("OPENAI_API_KEY", "offline-socket-fixture")
        .env("REAGENT_OPENAI_BASE_URL", &endpoint)
        .env(ROOT, root.path())
        .output()
        .unwrap();
    stop.store(true, Ordering::Release);
    server.join().unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    None
}

fn serve(args: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_reagent"))
        .arg("serve")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn ready(child: &mut Child) -> Value {
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    serde_json::from_str(&line).unwrap_or_else(|_| {
        let mut stderr = String::new();
        if child.try_wait().ok().flatten().is_some() || line.is_empty() {
            child
                .stderr
                .take()
                .unwrap()
                .read_to_string(&mut stderr)
                .unwrap();
        }
        panic!("not a ready line: {line:?}\n{stderr}")
    })
}

fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn send(id: &str, request_id: &str, text: &str) -> RunRef {
    let request = Request::SendMessage {
        request_id: request_id.into(),
        text: text.into(),
        note: None,
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({"method":"send_message","params":{"request_id":request_id,"text":text,"note":null}})
    );
    call::<CommandInfo>(id, &request).unwrap().run.unwrap()
}

fn finish(id: &str, run: &RunRef) -> RunResult {
    let run = Request::WaitRun { run: run.clone() };
    call::<RunInfo>(id, &run).unwrap().result.unwrap()
}

fn saved(id: &str) -> SavedSession {
    saved_sessions()
        .unwrap()
        .into_iter()
        .find(|s| s.session_id == id)
        .unwrap()
}

#[test]
fn a_served_session_answers_messages_questions_and_stops_over_its_socket() {
    let Some(root) =
        isolated("a_served_session_answers_messages_questions_and_stops_over_its_socket")
    else {
        return;
    };
    let work = root.join("work");
    std::fs::create_dir(&work).unwrap();
    let mut server = serve(&[
        "--workspace",
        work.to_str().unwrap(),
        "--model",
        "gpt-6.1-sol",
        "--agents=false",
        "--idle-exit",
        "2s",
    ]);
    let ready = ready(&mut server);
    let id = ready["session_id"].as_str().unwrap().to_owned();
    assert_eq!(ready["socket"], json!(socket_path(&id).unwrap()));

    let second = serve(&["--resume", &id]).wait_with_output().unwrap();
    assert!(!second.status.success());
    assert!(String::from_utf8_lossy(&second.stderr).contains("already"));

    let held = send(&id, "m1", "HOLD_ME and fix the test");
    eventually("the model request", || root.join("held").exists());
    let saved_mid_run = saved(&id);
    assert!(saved_mid_run.open);
    assert_eq!(saved_mid_run.phase, "model");

    let question = Request::Ask {
        request_id: "q1".into(),
        question: "ASK_ME what is left?".into(),
    };
    let asked = call::<CommandInfo>(&id, &question).unwrap().run.unwrap();
    assert_eq!(finish(&id, &asked).reply, b"Still working on it.");

    let cancel = Request::CancelRun { run: held.clone() };
    call::<RunInfo>(&id, &cancel).unwrap();
    assert_eq!(finish(&id, &held).status, "cancelled");
    let stopped = saved(&id);
    assert_eq!(
        (stopped.phase.as_str(), stopped.last_status.as_str()),
        ("terminal", "cancelled")
    );

    let next = send(&id, "m2", "FOLLOW_UP: carry on");
    assert_eq!(finish(&id, &next).reply, b"Done.");
    let page = read_saved_entries(&id, None, 100).unwrap();
    let said = |entry: &EntryView, words: &str| match &entry.content {
        EntryContent::User { text, .. } => text.bytes.starts_with(words.as_bytes()),
        _ => false,
    };
    assert!(page.entries.iter().any(|e| said(e, "HOLD_ME")));
    assert!(page.entries.iter().any(|e| said(e, "FOLLOW_UP")));
    assert_eq!(page.start + page.entries.len() as u64, page.total);
    let back = read_saved_entries(&id, Some(page.total - 1), 1).unwrap();
    assert_eq!((back.start, back.entries.len()), (page.total - 2, 1));

    let unknown = call::<Value>(
        &id,
        &Request::GetRun {
            run: RunRef {
                session: held.session.clone(),
                run_id: "missing".into(),
            },
        },
    );
    assert_eq!(unknown.unwrap_err().code, "not_found");

    let status = server.wait().unwrap();
    assert!(status.success());
    assert!(!socket_path(&id).unwrap().exists());
    let closed = saved(&id);
    assert!(!closed.open);
    assert_eq!(closed.last_status, "completed");
    assert_eq!(
        call::<SessionSnapshot>(&id, &Request::GetSnapshot)
            .unwrap_err()
            .code,
        "unavailable"
    );
}

#[test]
fn a_socket_reply_annotation_never_becomes_checkpointed_input() {
    let Some(root) = isolated("a_socket_reply_annotation_never_becomes_checkpointed_input") else {
        return;
    };
    let work = root.join("work");
    std::fs::create_dir(&work).unwrap();
    std::fs::write(work.join("fixture.txt"), b"readable fixture").unwrap();
    let mut server = serve(&[
        "--workspace",
        work.to_str().unwrap(),
        "--model",
        "gpt-6.1-sol",
        "--agents=false",
        "--idle-exit",
        "2s",
    ]);
    let id = ready(&mut server)["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let opted_in = |phase: &str| {
        let request: Request = serde_json::from_value(json!({"method":"send_message_with_options","params":{"request_id":phase,"text":format!("ANNOTATION_FIXTURE: {phase}"),"suggest_reply":true}})).unwrap();
        assert!(matches!(
            request,
            Request::SendMessageWithOptions {
                suggest_reply: true,
                ..
            }
        ));
        call::<CommandInfo>(&id, &request).unwrap().run.unwrap()
    };
    let one = finish(&id, &opted_in("one shot"));
    assert_eq!(
        (one.status.as_str(), one.steps, one.tool_calls),
        ("completed", 1, 0)
    );
    assert_eq!(one.suggested_reply.as_deref(), Some("Yes"));
    let phased = finish(&id, &opted_in("phased"));
    assert_eq!(
        (phased.status.as_str(), phased.steps, phased.tool_calls),
        ("completed", 1, 0)
    );
    assert!(phased.reply.ends_with(b"The checks passed."));
    assert_eq!(phased.suggested_reply.as_deref(), Some("Thanks"));
    let recovered = finish(&id, &opted_in("recovery"));
    assert_eq!(
        (
            recovered.status.as_str(),
            recovered.steps,
            recovered.tool_calls
        ),
        ("completed", 2, 0)
    );
    assert_eq!(recovered.reply, b"Recovered without an annotation.");
    assert!(recovered.suggested_reply.is_none());
    let mixed = finish(&id, &opted_in("mixed"));
    assert_eq!(
        (mixed.status.as_str(), mixed.steps, mixed.tool_calls),
        ("completed", 2, 1)
    );
    assert_eq!(mixed.suggested_reply.as_deref(), Some("Thanks"));
    let held = opted_in("cancel");
    eventually("the partial annotation", || {
        root.join("partial-annotation").exists()
    });
    call::<RunInfo>(&id, &Request::CancelRun { run: held.clone() }).unwrap();
    let cancelled = finish(&id, &held);
    assert_eq!(cancelled.status, "cancelled");
    assert!(cancelled.suggested_reply.is_none());
    assert!(server.wait().unwrap().success());

    let checkpoint = reagent::checkpoint::load(&id).unwrap();
    reagent::checkpoint::close(&id);
    let history = reagent::types::json_string(&checkpoint["history"]);
    assert!(!history.contains("suggest_reply"));
    assert!(!history.contains("discarded progress"));
    for discarded in [
        "one-hint",
        "phased-hint",
        "retry-hint",
        "unoffered-hint",
        "discarded-hint",
        "final-hint",
        "cancelled-hint",
    ] {
        assert!(!history.contains(discarded));
    }
    assert!(history.contains("opaque-test-signature"));

    let mut server = serve(&["--resume", &id, "--idle-exit", "2s"]);
    assert_eq!(ready(&mut server)["session_id"], id);
    let resumed = finish(&id, &send(&id, "next", "ANNOTATION_FIXTURE: resumed"));
    assert_eq!(resumed.status, "completed");
    assert_eq!(resumed.reply, b"Resumed with the real tool pair intact.");
    assert!(resumed.suggested_reply.is_none());
    let opt_out = finish(
        &id,
        &send(&id, "legacy", "ANNOTATION_FIXTURE: opt-out commentary"),
    );
    assert_eq!((opt_out.status.as_str(), opt_out.steps), ("completed", 1));
    assert_eq!(opt_out.reply, b"Legacy reply behavior.");
    assert!(opt_out.suggested_reply.is_none());
    let repeated = finish(&id, &opted_in("repeated nonfinal"));
    assert_eq!(
        (
            repeated.status.as_str(),
            repeated.steps,
            repeated.tool_calls
        ),
        ("protocol_error", 2, 0)
    );
    assert!(repeated.reply.is_empty());
    assert!(repeated.suggested_reply.is_none());
    assert!(server.wait().unwrap().success());
}
